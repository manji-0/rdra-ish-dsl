//! The twins two conditions of the certificate are held to in a test or `shadow` build: 2 by a
//! walk of the whole set per relation, which `leaves` starts at the relation's own level, and 3
//! by one projection of the set per group, which the one walk of `learn::every_asked` replaces.

use super::super::learn::{projection, Reached};
use super::super::mdd::Mdd;
use super::super::saturate::Rels;
use super::Within;

/// Holds `left`, the first of `roots` whose image of the set `root` leaves it, to a walk of
/// the set from its root per relation.
pub(super) fn check_images(m: &Mdd, root: u32, rels: &Rels, roots: &[u32], left: Option<usize>) {
    let mut within = Within::new(m, rels);
    let want = (roots.iter()).position(|&r| !within.image_within(root, r, root));
    assert!(
        left == want,
        "shadow: symbolic::leaves: the first image past the set is {left:?}, the reference's \
         {want:?}"
    );
    #[cfg(feature = "shadow")]
    crate::shadow::compared(crate::shadow::Twin::SymbolicImages);
}

/// Holds `all`, whether every projection of the set was asked, to the groups' projections.
pub(super) fn check_asked(reached: &Reached, all: bool) {
    let want = (reached.groups.iter().enumerate()).all(|(g, (_, reads))| {
        let (p, root) = projection(&reached.mdd, reached.root, reads, &reached.level_of);
        !p.full && p.rows(root).iter().all(|k| reached.asked.holds(g, k))
    });
    assert!(
        all == want,
        "shadow: symbolic::every_asked: every projection asked is {all}, the reference's {want}"
    );
    #[cfg(feature = "shadow")]
    crate::shadow::compared(crate::shadow::Twin::SymbolicAsked);
}
