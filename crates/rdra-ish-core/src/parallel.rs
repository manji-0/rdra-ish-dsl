//! Ordered parallel map over a bounded number of scoped threads.

use crate::stack::spawn_scoped;

/// How many threads parallel work uses: `RDRA_JOBS`, else the machine's cores, at most 8.
/// Each lifecycle cone holds its own reached states, so memory grows with the number.
pub fn jobs() -> usize {
    env_jobs().unwrap_or_else(|| cores().min(8))
}

/// How many threads one BFS run expands its moves on, its own included: `RDRA_JOBS`, else
/// [`bfs_threads_for`] of the machine's cores.
pub fn bfs_threads() -> usize {
    env_jobs().unwrap_or_else(|| bfs_threads_for(cores()))
}

/// The default BFS thread count for `cores` cores: a third of them, at least 4 and at most 12,
/// and never more than there are. One run gains nothing past 4 to 6 threads today, and #296's
/// model of 3.1 has food-permit-ops bound by its reader from about 6 on
/// (docs/design/native-bfs-parallel.md, "Helpers by need and the jobs cap").
pub fn bfs_threads_for(cores: usize) -> usize {
    (cores / 3).clamp(4, 12).min(cores.max(1))
}

thread_local! {
    /// Set inside [`one_at_a_time`] on its thread.
    static ONE_AT_A_TIME: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// `f()`, with each parallel step it takes on this thread run on this thread alone, whatever
/// `RDRA_JOBS` says: [`jobs`] and [`bfs_threads`] are 1 there, so [`in_parallel`] runs its
/// items in turn on the caller's thread and a BFS run takes no helper. The language server's
/// background check runs `check` this way, one cone at a time on one core (#214).
pub fn one_at_a_time<R>(f: impl FnOnce() -> R) -> R {
    /// Puts the flag back as it was, on a panic too.
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            ONE_AT_A_TIME.set(self.0);
        }
    }
    let _restore = Restore(ONE_AT_A_TIME.replace(true));
    f()
}

fn env_jobs() -> Option<usize> {
    if ONE_AT_A_TIME.get() {
        return Some(1);
    }
    std::env::var("RDRA_JOBS")
        .ok()
        .and_then(|v| v.trim().parse::<usize>().ok())
        .filter(|n| *n > 0)
}

fn cores() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get())
}

/// Threads that help a run beyond the one it runs on, taken from one budget for the whole
/// process: `bfs_threads()` less one. Runs that are themselves side by side (`in_parallel`) would
/// otherwise start `jobs()` helpers each. Dropping the value gives them back.
pub(crate) struct Helpers(usize);

static HELPING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

impl Helpers {
    /// Every helper the budget has left, which may be none.
    pub(crate) fn take() -> Helpers {
        Helpers::up_to(usize::MAX)
    }

    /// Up to `most` helpers of those the budget has left, which may be none.
    pub(crate) fn up_to(most: usize) -> Helpers {
        use std::sync::atomic::Ordering;
        // A test plants a fault on its own thread, which a helper would not see.
        #[cfg(test)]
        if crate::lifecycle::planted::any_dropped() {
            return Helpers(0);
        }
        let budget = bfs_threads().saturating_sub(1);
        let mut held = HELPING.load(Ordering::Relaxed);
        loop {
            let free = budget.saturating_sub(held).min(most);
            if free == 0 {
                return Helpers(0);
            }
            match HELPING.compare_exchange(held, held + free, Ordering::Relaxed, Ordering::Relaxed)
            {
                Ok(_) => return Helpers(free),
                Err(now) => held = now,
            }
        }
    }

    pub(crate) fn count(&self) -> usize {
        self.0
    }
}

impl Drop for Helpers {
    fn drop(&mut self) {
        HELPING.fetch_sub(self.0, std::sync::atomic::Ordering::Relaxed);
    }
}

/// `(here(), there())`: `there` on a helper thread while `here` runs on the caller's, when the
/// budget has a helper to spare (`Helpers`), else `here` and then `there` on the caller's. The
/// two must not depend on the order they run in, and `there` must read no thread-local state,
/// such as a test's planted fault. A panic in either is the caller's.
pub(crate) fn join<A, B: Send>(
    here: impl FnOnce() -> A,
    there: impl FnOnce() -> B + Send,
) -> (A, B) {
    let helper = Helpers::up_to(1);
    if helper.count() == 0 {
        let a = here();
        return (a, there());
    }
    std::thread::scope(|s| {
        let b = spawn_scoped(s, there);
        let a = here();
        let b = b
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
        (a, b)
    })
}

/// `f` of each item, in item order, on up to `threads` threads. One thread, or one item,
/// runs on the caller's.
pub fn in_parallel<T: Send, R: Send>(
    items: Vec<T>,
    threads: usize,
    f: impl Fn(T) -> R + Sync,
) -> Vec<R> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex;
    let threads = threads.min(items.len());
    if threads <= 1 {
        return items.into_iter().map(f).collect();
    }
    let slots: Vec<Mutex<Option<T>>> = items.into_iter().map(|t| Mutex::new(Some(t))).collect();
    let results: Vec<Mutex<Option<R>>> = slots.iter().map(|_| Mutex::new(None)).collect();
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..threads {
            spawn_scoped(s, || loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(slot) = slots.get(i) else { break };
                let item = slot
                    .lock()
                    .expect("an item slot")
                    .take()
                    .expect("taken once");
                *results[i].lock().expect("a result slot") = Some(f(item));
            });
        }
    });
    results
        .into_iter()
        .map(|r| {
            r.into_inner()
                .expect("a result slot")
                .expect("every item ran")
        })
        .collect()
}

/// `f` of each item, in item order, on the caller's thread and on each helper the budget has to
/// spare (`Helpers`), now or while items are left: the caller asks again before each item it
/// takes, so a step that starts while other runs hold the budget does not stay on one thread
/// once they give it back (#993).
pub(crate) fn with_helpers<T: Send, R: Send>(items: Vec<T>, f: impl Fn(T) -> R + Sync) -> Vec<R> {
    let grant = || Some(Helpers::up_to(1)).filter(|h| h.count() > 0);
    while_granted(items, grant, f)
}

/// `with_helpers`, a helper being what `grant` returns, held until its thread has no item left.
fn while_granted<T: Send, R: Send, H: Send>(
    items: Vec<T>,
    grant: impl Fn() -> Option<H>,
    f: impl Fn(T) -> R + Sync,
) -> Vec<R> {
    use std::sync::{Mutex, PoisonError};
    let n = items.len();
    let queue = Mutex::new(items.into_iter().enumerate());
    // No code that can panic runs under the lock, so a poisoned one still holds a whole queue.
    let lock = || queue.lock().unwrap_or_else(PoisonError::into_inner);
    let work = |ask: &dyn Fn()| {
        let mut done = Vec::new();
        loop {
            ask();
            let Some((i, item)) = lock().next() else {
                return done;
            };
            done.push((i, f(item)));
        }
    };
    let mut all = std::thread::scope(|s| {
        let helping = std::cell::RefCell::new(Vec::new());
        // One item is left for the caller itself.
        let ask = || {
            while lock().len() > 1 {
                let Some(helper) = grant() else { break };
                let work = &work;
                helping.borrow_mut().push(spawn_scoped(s, move || {
                    let _helper = helper;
                    work(&|| {})
                }));
            }
        };
        let mut all = work(&ask);
        for thread in helping.into_inner() {
            let done = thread.join();
            all.extend(done.unwrap_or_else(|panic| std::panic::resume_unwind(panic)));
        }
        all
    });
    debug_assert_eq!(all.len(), n);
    all.sort_unstable_by_key(|(i, _)| *i);
    all.into_iter().map(|(_, r)| r).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_run_takes_a_third_of_the_cores_from_4_to_12() {
        let got: Vec<usize> = [1, 2, 4, 8, 12, 18, 24, 36, 48, 64, 128]
            .into_iter()
            .map(bfs_threads_for)
            .collect();
        assert_eq!(got, [1, 2, 4, 4, 4, 6, 8, 12, 12, 12, 12]);
    }

    use super::{bfs_threads, bfs_threads_for, in_parallel, jobs, one_at_a_time, while_granted};

    /// Inside `one_at_a_time` every parallel step runs on the caller's thread, and outside it
    /// nothing changes, on a panic too.
    #[test]
    fn one_at_a_time_keeps_each_step_on_the_callers_thread() {
        let before = (jobs(), bfs_threads());
        let caller = std::thread::current().id();
        let threads = one_at_a_time(|| {
            assert_eq!((jobs(), bfs_threads()), (1, 1));
            in_parallel((0..16).collect(), jobs(), |_: u32| {
                std::thread::current().id()
            })
        });
        assert!(threads.iter().all(|t| *t == caller));
        assert_eq!((jobs(), bfs_threads()), before);
        let panicked = std::panic::catch_unwind(|| one_at_a_time(|| panic!("inside")));
        assert!(panicked.is_err());
        assert_eq!((jobs(), bfs_threads()), before);
    }

    /// The results come back in item order whatever the thread count, and each item runs
    /// once.
    #[test]
    fn results_keep_the_item_order_on_any_thread_count() {
        let items: Vec<u64> = (0..200).collect();
        let slow_square = |n: u64| {
            // Later items finish first on several threads.
            std::thread::sleep(std::time::Duration::from_micros(200 - n));
            n * n
        };
        let alone = in_parallel(items.clone(), 1, slow_square);
        for threads in [2, 4, 16, 500] {
            assert_eq!(in_parallel(items.clone(), threads, slow_square), alone);
        }
        assert_eq!(alone[7], 49);
        assert!(in_parallel(Vec::<u64>::new(), 4, slow_square).is_empty());
    }

    /// A helper that comes free after the step began takes items from then on, and is given
    /// back; the results keep the item order.
    #[test]
    fn a_step_takes_the_helpers_that_come_free_while_it_runs() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;
        let caller = std::thread::current().id();
        let started = AtomicUsize::new(0);
        let budget = Arc::new(());
        // None to spare until the third item, then two.
        let grant = || {
            let free = started.load(Ordering::SeqCst) >= 3 && Arc::strong_count(&budget) < 3;
            free.then(|| budget.clone())
        };
        let got = while_granted((0..60).collect(), grant, |i: usize| {
            started.fetch_add(1, Ordering::SeqCst);
            std::thread::sleep(std::time::Duration::from_millis(2));
            (i, std::thread::current().id())
        });
        assert!(got.iter().map(|(i, _)| *i).eq(0..60));
        assert!(got[..3].iter().all(|(_, t)| *t == caller));
        let threads: std::collections::HashSet<_> = got.iter().map(|(_, t)| *t).collect();
        assert_eq!(threads.len(), 3);
        assert_eq!(Arc::strong_count(&budget), 1);
        // With no helper at any time, the caller runs every item.
        let alone = while_granted(
            vec![1, 2, 3],
            || None::<()>,
            |i| (i * i, std::thread::current().id()),
        );
        assert_eq!(alone, [(1, caller), (4, caller), (9, caller)]);
    }
}
