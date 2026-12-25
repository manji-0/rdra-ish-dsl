//! PROTOTYPE: pattern coverage of use-case calls by cones of influence.
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::time::Instant;

use super::cone::VarSet;
use super::explore::{Caps, ComponentRun};
use super::expr::{State, StateSlice};
use super::types::{ActId, Action, ActionOrigin, Effect, ParamRole};
use super::TransitionSystem;

type Key = (u16, Vec<u8>, Vec<u8>);

impl TransitionSystem {
    fn pat_written_cells(&self, a: &Action, b: &[u8]) -> Vec<usize> {
        let mut out = Vec::new();
        for e in &a.effects {
            match e {
                Effect::Create { param } | Effect::Delete { param } => {
                    let d = self.entity(a.params[usize::from(*param)].entity);
                    out.push(self.offset(d.exists) + usize::from(b[usize::from(*param)]));
                }
                Effect::Assign { var, param, .. }
                | Effect::Transition { var, param, .. }
                | Effect::Choose { var, param, .. } => {
                    out.push(self.offset(*var) + usize::from(b[usize::from(*param)]));
                }
                Effect::Tick => {}
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }

    /// (action, binding, footprint before, written cells after)
    fn move_key(&self, act: ActId, b: &[u8], pre: &StateSlice, post: &StateSlice) -> Key {
        let a = &self.actions[act.index()];
        let reads = self.step_cells(a, b);
        let writes = self.pat_written_cells(a, b);
        let mut v: Vec<u8> = reads.iter().map(|&c| pre.0[c]).collect();
        v.push(255);
        v.extend(writes.iter().map(|&c| pre.0[c]));
        v.push(255);
        v.extend(writes.iter().map(|&c| post.0[c]));
        (a.source.0, b.to_vec(), v)
    }

    /// Present-row bindings of use-case actions that make no move, by footprint before.
    fn refused_keys(
        &self,
        s: &StateSlice,
        moved: &HashSet<(u16, Vec<u8>)>,
        out: &mut dyn FnMut(Key),
        only: &BTreeSet<u16>,
    ) {
        for (i, a) in self.actions.iter().enumerate() {
            if !matches!(a.origin, ActionOrigin::UseCase { .. }) || !only.contains(&a.source.0) {
                continue;
            }
            let mut bs: Vec<Vec<u8>> = vec![vec![]];
            for p in &a.params {
                let slots: Vec<u8> = (0..self.slots(p.entity))
                    .filter(|&j| match p.role {
                        ParamRole::New => self.is_candidate(p, j as u8, s),
                        _ => s.is_present(self, p.entity, j),
                    })
                    .map(|j| j as u8)
                    .collect();
                bs = bs
                    .into_iter()
                    .flat_map(|b| {
                        slots.iter().map(move |x| {
                            let mut b = b.clone();
                            b.push(*x);
                            b
                        })
                    })
                    .collect();
            }
            for b in bs {
                if moved.contains(&(i as u16, b.clone())) {
                    continue;
                }
                let v = self.step_cells(a, &b).iter().map(|&c| s.0[c]).collect();
                out((a.source.0, b, v));
            }
        }
    }

    /// The exact cone of one action's footprint.
    pub fn call_cone(&self, act: ActId) -> (VarSet, BTreeSet<ActId>) {
        let a = &self.actions[act.index()];
        let mut seed = self.step_reads(a);
        seed.extend(self.action_writes(a));
        let keep = self.keep_writers(&mut seed, [act].into(), true);
        (self.cone(&seed, &keep), keep)
    }
}

fn keys(
    run: &ComponentRun,
    only: &BTreeSet<u16>,
    refused: bool,
) -> (HashSet<Key>, HashSet<Key>, usize) {
    let ts = &run.system;
    let (mut m, mut r) = (HashSet::new(), HashSet::new());
    let mut moved: Vec<HashSet<(u16, Vec<u8>)>> =
        vec![HashSet::new(); if refused { run.states.len() } else { 0 }];
    let mut n = 0;
    for e in run.edges() {
        let (act, b) = run.step(e);
        let a = &ts.actions[act.index()];
        if !matches!(a.origin, ActionOrigin::UseCase { .. }) {
            continue;
        }
        n += 1;
        if refused {
            moved[e.from as usize].insert((act.0, b.to_vec()));
        }
        if only.contains(&a.source.0) {
            m.insert(ts.move_key(
                act,
                b,
                &run.states.at(e.from as usize),
                &run.states.at(e.to as usize),
            ));
        }
    }
    if refused {
        for s in 0..run.states.len() {
            ts.refused_keys(
                &run.states.at(s),
                &moved[s],
                &mut |k| {
                    r.insert(k);
                },
                only,
            );
        }
    }
    (m, r, n)
}

/// Measures the capped whole-system BFS against the cones, then walks.
pub fn measure(ts: &TransitionSystem, cap: usize, cone_cap: usize) {
    let caps = |c| Caps::new(Caps::for_instances(1).patterns, c).without_views();
    let all: BTreeSet<u16> = ts.actions.iter().map(|a| a.source.0).collect();
    let ucs = ts
        .actions
        .iter()
        .filter(|a| matches!(a.origin, ActionOrigin::UseCase { .. }))
        .count();
    let t = Instant::now();
    let run = ts.clone().run(caps(cap));
    let bfs = t.elapsed();
    let full = run.complete && run.states.len() < 50_000;
    let (gm, gr, moves) = keys(&run, &all, full);
    let acts_hit: BTreeSet<u16> = gm.iter().map(|k| k.0).collect();
    println!(
        "whole: complete={} states={} moves={} bfs={:.2}s patterns={} actions hit={}/{}",
        run.complete,
        run.states.len(),
        moves,
        bfs.as_secs_f64(),
        gm.len(),
        acts_hit.len(),
        ucs
    );

    let t = Instant::now();
    let mut cones: BTreeMap<Vec<usize>, (VarSet, BTreeSet<ActId>, BTreeSet<u16>)> = BTreeMap::new();
    for act in ts.action_ids() {
        if !matches!(ts.actions[act.index()].origin, ActionOrigin::UseCase { .. }) {
            continue;
        }
        let (vars, keep) = ts.call_cone(act);
        let e = cones
            .entry(vars.iter().map(|v| v.index()).collect())
            .or_insert((vars, keep.clone(), BTreeSet::new()));
        e.1.extend(keep);
        e.2.insert(ts.actions[act.index()].source.0);
    }
    let (mut cm, mut cr) = (HashSet::new(), HashSet::new());
    let mut runs = Vec::new();
    let mut lines = Vec::new();
    for (vars, keep, own) in cones.into_values() {
        let t = Instant::now();
        let run = ts.restrict_to(&vars, &keep).run(caps(cone_cap));
        let el = t.elapsed().as_secs_f64();
        let (m, r, n) = keys(&run, &own, run.complete);
        lines.push(format!("  cone vars={}/{} calls={} complete={} states={} moves={} patterns={} refused={} bfs={:.2}s", vars.len(), ts.vars.len(), own.len(), run.complete, run.states.len(), n, m.len(), r.len(), el));
        cm.extend(m);
        cr.extend(r);
        runs.push((vars, run, own));
    }
    let el = t.elapsed().as_secs_f64();
    lines.sort();
    lines.iter().for_each(|l| println!("{l}"));
    let inc = runs.iter().filter(|r| !r.1.complete).count();
    println!("cones: {} incomplete={} total={:.2}s patterns={} refused={} | whole missed={} whole-only={}", runs.len(), inc, el, cm.len(), cr.len(), cm.difference(&gm).count(), gm.difference(&cm).count());
    if full {
        println!(
            "exact: refused cones-only={} whole-only={} moves cones-only={} whole-only={}",
            cr.difference(&gr).count(),
            gr.difference(&cr).count(),
            cm.difference(&gm).count(),
            gm.difference(&cm).count()
        );
    }
    if inc == 0 || std::env::var("WALK").is_ok() {
        walk(ts, &runs, &cm, &cr);
    }
}

struct Net {
    vars: VarSet,
    index: HashMap<Vec<u8>, u32>,
    out: Vec<Vec<(u32, u16, Vec<u8>, usize)>>, // to, source act, binding, target id or MAX
    refused: Vec<Vec<usize>>,
    open_at: Vec<u32>, // open targets per state
    roots: Vec<u32>,
    left: usize,
}

fn walk(
    ts: &TransitionSystem,
    runs: &[(VarSet, ComponentRun, BTreeSet<u16>)],
    cm: &HashSet<Key>,
    cr: &HashSet<Key>,
) {
    let t = Instant::now();
    let mut ids: HashMap<(bool, Key), usize> = HashMap::new();
    let mut where_: Vec<Vec<(usize, u32)>> = Vec::new();
    let mut nets = Vec::new();
    for (ni, (vars, run, own)) in runs.iter().enumerate() {
        let c = &run.system;
        let n = run.states.len();
        let mut out: Vec<Vec<(u32, u16, Vec<u8>, usize)>> = vec![vec![]; n];
        let mut open_at = vec![0; n];
        let mut left = 0;
        let mut id = |k: (bool, Key), s: u32, open_at: &mut Vec<u32>, left: &mut usize| {
            let x = *ids.entry(k).or_insert_with(|| {
                where_.push(vec![]);
                *left += 1;
                where_.len() - 1
            });
            if !where_[x].contains(&(ni, s)) {
                where_[x].push((ni, s));
                open_at[s as usize] += 1;
            }
            x
        };
        let mut moved: Vec<HashSet<(u16, Vec<u8>)>> = vec![HashSet::new(); n];
        for e in run.edges() {
            let (act, b) = run.step(e);
            let a = &c.actions[act.index()];
            moved[e.from as usize].insert((act.0, b.to_vec()));
            let k = if own.contains(&a.source.0) {
                id(
                    (
                        true,
                        c.move_key(
                            act,
                            b,
                            &run.states.at(e.from as usize),
                            &run.states.at(e.to as usize),
                        ),
                    ),
                    e.from,
                    &mut open_at,
                    &mut left,
                )
            } else {
                usize::MAX
            };
            out[e.from as usize].push((e.to, a.source.0, b.to_vec(), k));
        }
        let mut refused = vec![vec![]; n];
        let mut index = HashMap::new();
        for s in 0..n {
            let st = run.states.at(s);
            index.insert(st.0.to_vec(), s as u32);
            let mut ks = vec![];
            c.refused_keys(&st, &moved[s], &mut |k| ks.push(k), own);
            for k in ks {
                refused[s].push(id((false, k), s as u32, &mut open_at, &mut left));
            }
        }
        let roots = (0..n as u32).filter(|&s| run.parent(s).is_none()).collect();
        nets.push(Net {
            vars: vars.clone(),
            index,
            out,
            refused,
            open_at,
            roots,
            left,
        });
    }
    let total = where_.len();
    let mut done = vec![false; total];
    let prep = t.elapsed();
    // Independent bookkeeping, computed on the whole system only.
    let (mut seen_m, mut seen_r): (HashSet<Key>, HashSet<Key>) = Default::default();
    let all: BTreeSet<u16> = ts.actions.iter().map(|a| a.source.0).collect();
    let inits = ts.initial_states();
    let (mut traces, mut calls, mut refusals, mut fail) = (0, 0, 0, 0);
    let mut states: HashSet<State> = HashSet::new();
    let mut longest = 0;
    let owner: Vec<usize> = where_.iter().map(|w| w[0].0).collect();
    let finish = |x: usize, done: &mut Vec<bool>, nets: &mut Vec<Net>| {
        if done[x] {
            return false;
        }
        done[x] = true;
        nets[owner[x]].left -= 1;
        for &(n, s) in &where_[x] {
            nets[n].open_at[s as usize] -= 1;
        }
        true
    };
    // The nearest open target of any net from each net's state: a path of cone moves.
    let nearest = |nets: &Vec<Net>,
                   done: &Vec<bool>,
                   at: &dyn Fn(usize) -> Vec<u32>|
     -> Option<(usize, u32, Vec<(u32, u16, Vec<u8>)>)> {
        let mut best: Option<(usize, u32, Vec<(u32, u16, Vec<u8>)>)> = None;
        for (ni, net) in nets.iter().enumerate().filter(|(_, n)| n.left > 0) {
            let limit = best.as_ref().map_or(usize::MAX, |b| b.2.len());
            let mut from: HashMap<u32, Option<(u32, usize)>> = HashMap::new();
            let mut q = VecDeque::new();
            for r in at(ni) {
                if from.insert(r, None).is_none() {
                    q.push_back((r, 0usize));
                }
            }
            while let Some((s, d)) = q.pop_front() {
                if d >= limit {
                    break;
                }
                if net.open_at[s as usize] > 0 {
                    let mut path = vec![];
                    // the call itself, when the open target is a move
                    if let Some(e) = net.out[s as usize]
                        .iter()
                        .find(|e| e.3 != usize::MAX && !done[e.3])
                    {
                        path.push((e.0, e.1, e.2.clone()));
                    }
                    let mut x = s;
                    while let Some(Some((p, i))) = from.get(&x) {
                        let e = &net.out[*p as usize][*i];
                        path.push((e.0, e.1, e.2.clone()));
                        x = *p;
                    }
                    path.reverse();
                    if best.as_ref().is_none_or(|b| path.len() < b.2.len()) {
                        best = Some((ni, x, path));
                    }
                    break;
                }
                for (i, e) in net.out[s as usize].iter().enumerate() {
                    if let std::collections::hash_map::Entry::Vacant(v) = from.entry(e.0) {
                        v.insert(Some((s, i)));
                        q.push_back((e.0, d + 1));
                    }
                }
            }
        }
        best
    };
    let mut g: Option<State> = None;
    let mut len = 0;
    let mut stuck: HashSet<usize> = HashSet::new();
    loop {
        // arrive
        if let Some(s) = &g {
            states.insert(s.clone());
            let mut found = vec![];
            for net in &nets {
                let c = net.index[&ts.project(s, &net.vars).0.to_vec()];
                found.extend(
                    net.refused[c as usize]
                        .iter()
                        .copied()
                        .filter(|x| !done[*x]),
                );
            }
            let mut any = false;
            for x in found {
                if finish(x, &mut done, &mut nets) {
                    refusals += 1;
                    any = true;
                }
            }
            if any {
                let moved: HashSet<(u16, Vec<u8>)> =
                    ts.moves(s).map(|m| (m.act.0, m.params.to_vec())).collect();
                ts.refused_keys(
                    s,
                    &moved,
                    &mut |k| {
                        seen_r.insert(k);
                    },
                    &all,
                );
            }
        }
        let plan = g.as_ref().and_then(|s| {
            nearest(&nets, &done, &|ni| {
                vec![nets[ni].index[&ts.project(s, &nets[ni].vars).0.to_vec()]]
            })
        });
        let Some((ni, _, path)) = plan else {
            if nets
                .iter()
                .enumerate()
                .all(|(i, n)| n.left == 0 || stuck.contains(&i))
            {
                break;
            }
            let Some((ni, root, _)) = nearest(&nets, &done, &|ni| nets[ni].roots.clone()) else {
                break;
            };
            let net = &nets[ni];
            let init = inits
                .iter()
                .find(|s| net.index[&ts.project(s, &net.vars).0.to_vec()] == root)
                .expect("a cone's initial state lifts");
            g = Some(init.clone());
            traces += 1;
            longest = longest.max(len);
            len = 0;
            continue;
        };
        for (to, src, b) in path {
            let s = g.clone().unwrap();
            let want = &nets[ni];
            let next = ts
                .moves(&s)
                .filter(|m| m.act.0 == src && (m.params.len() != b.len() || m.params[..] == b[..]))
                .find(|m| want.index[&ts.project(&m.next, &want.vars).0.to_vec()] == to);
            let Some(m) = next else {
                fail += 1;
                stuck.insert(ni);
                g = None;
                break;
            };
            let mut hit = vec![];
            for net in &nets {
                let (x, y) = (
                    net.index[&ts.project(&s, &net.vars).0.to_vec()],
                    net.index[&ts.project(&m.next, &net.vars).0.to_vec()],
                );
                hit.extend(
                    net.out[x as usize]
                        .iter()
                        .filter(|e| {
                            e.0 == y && e.1 == src && e.3 != usize::MAX && e.2[..] == m.params[..]
                        })
                        .map(|e| e.3),
                );
            }
            for x in hit {
                finish(x, &mut done, &mut nets);
            }
            if matches!(
                ts.actions[m.act.index()].origin,
                ActionOrigin::UseCase { .. }
            ) {
                calls += 1;
                len += 1;
                seen_m.insert(ts.move_key(m.act, &m.params, &s, &m.next));
            }
            g = Some(m.next.clone());
            states.insert(m.next);
        }
        if fail > 20 {
            break;
        }
    }
    println!("walk: prep={:.2}s total={:.2}s traces={} calls={} refused={} states={} longest={} liftfail={} | replayed on whole: moves {}/{} refused {}/{}",
        prep.as_secs_f64(), t.elapsed().as_secs_f64(), traces, calls, refusals, states.len(), longest.max(len), fail,
        cm.intersection(&seen_m).count(), cm.len(), cr.intersection(&seen_r).count(), cr.len());
}
