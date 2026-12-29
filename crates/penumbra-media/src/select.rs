//! Active player selection.

use std::cmp::Reverse;

use penumbra_core::PlaybackStatus;

/// A player that the rules allow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Candidate<'a> {
    pub(crate) name: &'a str,
    pub(crate) status: PlaybackStatus,
    /// The index of the first matching prefer glob.
    pub(crate) rank: Option<usize>,
    /// True when the track names a cover.
    pub(crate) has_art: bool,
    /// Grows each time the player appears or starts playing.
    pub(crate) started: u64,
}

impl Candidate<'_> {
    /// Sorts by prefer order first, then by cover art, then by the most recent start.
    ///
    /// Cover art comes before the start because some players mirror another player without its
    /// cover, for example KDE Connect.
    fn key(&self) -> (usize, bool, Reverse<u64>) {
        (
            self.rank.unwrap_or(usize::MAX),
            !self.has_art,
            Reverse(self.started),
        )
    }
}

/// Picks the active player.
///
/// 1. The first `Playing` player by prefer order.
/// 2. The most recently started `Playing` player with cover art, then without cover art.
/// 3. With no `Playing` player, the last active player.
/// 4. Without a last active player, the best remaining player by the same order.
pub(crate) fn choose<'a>(candidates: &[Candidate<'a>], last: Option<&str>) -> Option<&'a str> {
    let playing = candidates
        .iter()
        .filter(|c| c.status == PlaybackStatus::Playing)
        .min_by_key(|c| c.key());
    if let Some(player) = playing {
        return Some(player.name);
    }
    if let Some(kept) = candidates.iter().find(|c| Some(c.name) == last) {
        return Some(kept.name);
    }
    candidates.iter().min_by_key(|c| c.key()).map(|c| c.name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use PlaybackStatus::{Paused, Playing, Stopped};
    use rstest::rstest;

    fn c(name: &str, status: PlaybackStatus, rank: Option<usize>, started: u64) -> Candidate<'_> {
        Candidate {
            name,
            status,
            rank,
            has_art: false,
            started,
        }
    }

    fn art(candidate: Candidate<'_>) -> Candidate<'_> {
        Candidate {
            has_art: true,
            ..candidate
        }
    }

    #[rstest]
    #[case::none(&[], None, None)]
    #[case::only_one(&[c("a", Paused, None, 1)], None, Some("a"))]
    #[case::playing_wins(&[c("a", Paused, None, 2), c("b", Playing, None, 1)], Some("a"), Some("b"))]
    #[case::prefer_order(&[c("a", Playing, Some(1), 3), c("b", Playing, Some(0), 1)], None, Some("b"))]
    #[case::preferred_beats_unranked(&[c("a", Playing, None, 3), c("b", Playing, Some(4), 1)], None, Some("b"))]
    #[case::most_recent(&[c("a", Playing, None, 1), c("b", Playing, None, 2)], None, Some("b"))]
    #[case::same_rank_most_recent(&[c("a", Playing, Some(0), 5), c("b", Playing, Some(0), 2)], None, Some("a"))]
    #[case::art_beats_most_recent(&[art(c("a", Playing, None, 1)), c("b", Playing, None, 2)], Some("b"), Some("a"))]
    #[case::prefer_beats_art(&[art(c("a", Playing, None, 1)), c("b", Playing, Some(0), 2)], None, Some("b"))]
    #[case::playing_beats_art(&[art(c("a", Paused, None, 2)), c("b", Playing, None, 1)], None, Some("b"))]
    #[case::keeps_last(&[c("a", Paused, Some(0), 3), c("b", Stopped, None, 1)], Some("b"), Some("b"))]
    #[case::last_gone(&[c("a", Paused, None, 1), c("b", Stopped, None, 2)], Some("x"), Some("b"))]
    #[case::fallback_by_prefer(&[c("a", Paused, Some(0), 1), c("b", Paused, None, 2)], None, Some("a"))]
    fn choose_follows_the_order(
        #[case] candidates: &[Candidate<'static>],
        #[case] last: Option<&str>,
        #[case] expected: Option<&str>,
    ) {
        assert_eq!(choose(candidates, last), expected);
    }
}
