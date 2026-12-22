//! Condition 3 of the certificate by one projection of the set per group, which the one walk of
//! `learn::every_asked` replaces: the twin it is held to in a test or `shadow` build.

use super::super::learn::{projection, Reached};

/// Holds `all`, whether every projection of the set was asked, to the groups' projections.
pub(super) fn check_asked(reached: &Reached, all: bool) {
    let want = (reached.groups.iter().zip(&reached.asked)).all(|((_, reads), asked)| {
        let (p, root) = projection(&reached.mdd, reached.root, reads, &reached.level_of);
        !p.full && p.rows(root).iter().all(|k| asked.contains(&k[..]))
    });
    assert!(
        all == want,
        "shadow: symbolic::every_asked: every projection asked is {all}, the reference's {want}"
    );
    #[cfg(feature = "shadow")]
    crate::shadow::compared(crate::shadow::Twin::SymbolicAsked);
}
