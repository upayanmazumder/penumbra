//! Player rules from the `[players]` config section.

use globset::{Glob, GlobSet, GlobSetBuilder};
use penumbra_core::config::PlayersConfig;

use crate::MPRIS_PREFIX;
use crate::error::MediaError;

/// A proxy of another player. The player behind it is on the bus too.
const PROXY_PLAYER: &str = "playerctld";

/// Which players to prefer and which to ignore.
///
/// Each entry is a glob on the bus name without the `org.mpris.MediaPlayer2.` prefix.
/// `prefer` lists globs in priority order.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PlayerRules {
    pub prefer: Vec<String>,
    pub ignore: Vec<String>,
}

impl From<&PlayersConfig> for PlayerRules {
    fn from(config: &PlayersConfig) -> Self {
        Self {
            prefer: config.prefer.clone(),
            ignore: config.ignore.clone(),
        }
    }
}

/// [`PlayerRules`] with compiled globs.
#[derive(Debug, Clone)]
pub(crate) struct CompiledRules {
    prefer: GlobSet,
    ignore: GlobSet,
}

impl CompiledRules {
    pub(crate) fn new(rules: &PlayerRules) -> Result<Self, MediaError> {
        Ok(Self {
            prefer: build(&rules.prefer)?,
            ignore: build(&rules.ignore)?,
        })
    }

    /// Returns true for the proxy player and when an ignore glob matches the bus name.
    pub(crate) fn is_ignored(&self, bus_name: &str) -> bool {
        let name = suffix(bus_name);
        name == PROXY_PLAYER || self.ignore.is_match(name)
    }

    /// Returns the index of the first prefer glob that matches the bus name.
    pub(crate) fn rank(&self, bus_name: &str) -> Option<usize> {
        self.prefer.matches(suffix(bus_name)).into_iter().min()
    }
}

fn build(globs: &[String]) -> Result<GlobSet, MediaError> {
    let mut builder = GlobSetBuilder::new();
    for glob in globs {
        let parsed = Glob::new(glob).map_err(|source| MediaError::Glob {
            glob: glob.clone(),
            source,
        })?;
        builder.add(parsed);
    }
    builder.build().map_err(|source| MediaError::Glob {
        glob: globs.join(", "),
        source,
    })
}

/// Strips the MPRIS prefix from a bus name.
pub(crate) fn suffix(bus_name: &str) -> &str {
    bus_name.strip_prefix(MPRIS_PREFIX).unwrap_or(bus_name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    fn rules(prefer: &[&str], ignore: &[&str]) -> CompiledRules {
        let rules = PlayerRules {
            prefer: prefer.iter().map(|s| (*s).to_owned()).collect(),
            ignore: ignore.iter().map(|s| (*s).to_owned()).collect(),
        };
        CompiledRules::new(&rules).unwrap()
    }

    #[rstest]
    #[case("org.mpris.MediaPlayer2.firefox.instance_1_42", true)]
    #[case("org.mpris.MediaPlayer2.firefox", true)]
    #[case("org.mpris.MediaPlayer2.spotify", false)]
    #[case("org.mpris.MediaPlayer2.chromium.instance7", true)]
    #[case("org.mpris.MediaPlayer2.playerctld", true)]
    fn ignore_matches_the_suffix(#[case] name: &str, #[case] ignored: bool) {
        let rules = rules(&[], &["firefox*", "chromium.*"]);
        assert_eq!(rules.is_ignored(name), ignored);
    }

    #[rstest]
    #[case("org.mpris.MediaPlayer2.spotify", Some(0))]
    #[case("org.mpris.MediaPlayer2.mpv", Some(1))]
    #[case("org.mpris.MediaPlayer2.vlc", Some(1))]
    #[case("org.mpris.MediaPlayer2.firefox", Some(2))]
    fn rank_follows_prefer_order(#[case] name: &str, #[case] rank: Option<usize>) {
        let rules = rules(&["spotify", "{mpv,vlc}", "*"], &[]);
        assert_eq!(rules.rank(name), rank);
    }

    #[test]
    fn rank_is_none_without_a_match() {
        let rules = rules(&["spotify"], &[]);
        assert_eq!(rules.rank("org.mpris.MediaPlayer2.mpv"), None);
    }

    #[test]
    fn rank_takes_the_first_matching_glob() {
        let rules = rules(&["*", "spotify"], &[]);
        assert_eq!(rules.rank("org.mpris.MediaPlayer2.spotify"), Some(0));
    }

    #[test]
    fn bad_glob_is_an_error() {
        let rules = PlayerRules {
            prefer: vec!["[".to_owned()],
            ignore: Vec::new(),
        };
        let error = CompiledRules::new(&rules).unwrap_err();
        assert!(matches!(error, MediaError::Glob { glob, .. } if glob == "["));
    }

    #[test]
    fn rules_come_from_the_config() {
        let config = PlayersConfig {
            prefer: vec!["spotify".to_owned()],
            ignore: vec!["firefox*".to_owned()],
        };
        let rules = PlayerRules::from(&config);
        assert_eq!(rules.prefer, ["spotify"]);
        assert_eq!(rules.ignore, ["firefox*"]);
    }
}
