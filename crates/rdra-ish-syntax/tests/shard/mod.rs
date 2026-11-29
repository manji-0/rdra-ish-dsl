//! Shards of a test's inputs, so that each test a pull request runs stays under the 10 s a
//! test it has (`.config/nextest.toml`) without leaving an input out. A test file includes
//! this module with `#[macro_use] mod shard;`, and each uses part of it.
#![allow(dead_code)]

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

/// The 64-bit FNV-1a hash of `key`.
pub fn fnv1a(key: &str) -> u64 {
    (key.bytes()).fold(0xCBF2_9CE4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01B3)
    })
}

/// Whether the input named `key` is in shard `shard` of `of`: its FNV-1a hash modulo `of`.
/// For inputs read from a directory, keyed by a name that does not depend on the machine (a
/// path from the repository root): an input keeps its shard whatever inputs are added or
/// removed beside it. A fixed generated list takes [`shard`] instead.
pub fn in_shard(key: &str, shard: usize, of: usize) -> bool {
    assert!(shard < of, "shard {shard} of {of}");
    fnv1a(key) % of as u64 == shard as u64
}

/// Asserts that each of `keys` is in exactly one of the `of` shards of [`in_shard`].
pub fn assert_keys_partition<'a>(keys: impl IntoIterator<Item = &'a str>, of: usize) {
    for key in keys {
        let holders: Vec<usize> = (0..of).filter(|&s| in_shard(key, s, of)).collect();
        assert_eq!(holders.len(), 1, "{key} is in shards {holders:?} of {of}");
    }
}

#[test]
fn the_name_shards_partition_their_inputs() {
    // A known value of FNV-1a 64, so that the hash and with it every shard stays put.
    assert_eq!(fnv1a("a"), 0xAF63_DC4C_8601_EC8C);
    let keys: Vec<String> = (0..500).map(|i| format!("samples/case_{i}.rdra")).collect();
    for of in 1..12 {
        assert_keys_partition(keys.iter().map(String::as_str), of);
    }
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
