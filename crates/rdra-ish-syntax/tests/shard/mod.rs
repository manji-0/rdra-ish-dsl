//! Shards of a test's inputs, so that each test a pull request runs stays under the 10 s a
//! test it has (`.config/nextest.toml`) without leaving an input out. A test file includes
//! this module with `#[macro_use] mod shard;`.

/// One test per shard of `$run`'s inputs, each calling `$run(shard, of)`; `$run` takes the
/// inputs of its shard through [`shard`]. The build checks that the shards are listed 0, 1,
/// ... up to `of`, so together they run every input once.
macro_rules! shards {
    ($run:path, of $of:literal: $($name:ident = $shard:literal),+ $(,)?) => {
        $(
            #[test]
            fn $name() {
                $run($shard, $of)
            }
        )+
        const _: () = {
            let shards: &[usize] = &[$($shard),+];
            assert!(shards.len() == $of, "one test per shard");
            let mut i = 0;
            while i < shards.len() {
                assert!(shards[i] == i, "the shards are listed 0, 1, ... in order");
                i += 1;
            }
        };
    };
}

/// The items of shard `shard` of `of`, each with its index among all of them: those whose
/// index is `shard` modulo `of`. The shards of a list partition it
/// (`the_shards_partition_their_inputs`).
pub fn shard<T>(
    items: impl IntoIterator<Item = T>,
    shard: usize,
    of: usize,
) -> impl Iterator<Item = (usize, T)> {
    assert!(shard < of, "shard {shard} of {of}");
    (items.into_iter().enumerate()).filter(move |(i, _)| i % of == shard)
}

#[test]
fn the_shards_partition_their_inputs() {
    for n in 0..64 {
        for of in 1..9 {
            let mut seen: Vec<usize> = (0..of)
                .flat_map(|s| {
                    shard(0..n, s, of).map(|(i, x)| {
                        assert_eq!(i, x, "the index is the item's own");
                        x
                    })
                })
                .collect();
            seen.sort_unstable();
            assert_eq!(seen, (0..n).collect::<Vec<_>>(), "{of} shards of {n}");
        }
    }
}
