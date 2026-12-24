//! The command definition. Man pages and completions come from it too.

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};

/// Controls the penumbra edge glow daemon.
#[derive(Debug, Parser)]
#[command(name = "penumbra", version)]
#[command(after_help = EXIT_CODES)]
pub(crate) struct Cli {
    #[command(subcommand)]
    pub(crate) command: Commands,
}

const EXIT_CODES: &str = "\
Exit codes:
  0  The command succeeded.
  1  The input is not valid.
  2  penumbrad is not running.
  3  A D-Bus call failed.";

#[derive(Debug, Subcommand)]
pub(crate) enum Commands {
    /// Shows the playback status, the track and the palette.
    Status(StatusArgs),
    /// Prints a line for each daemon signal until the daemon stops.
    Watch(WatchArgs),
    /// Shows the glow.
    Enable,
    /// Hides the glow.
    Disable,
    /// Shows or hides the glow.
    Toggle,
    /// Switches to an effect by name.
    Effect {
        /// The effect name, for example glow.
        name: String,
    },
    /// Lists or checks effects.
    #[command(subcommand)]
    Effects(EffectsCommand),
    /// Sets one config value.
    Set {
        /// The dotted config key, for example glow.thickness.
        key: String,
        /// The value as TOML, for example 12, true or '"gradient"'.
        #[arg(allow_hyphen_values = true)]
        value: String,
    },
    /// Prints the effective config or one value of it.
    Get {
        /// The dotted config key. Without a key the whole config prints.
        key: Option<String>,
    },
    /// Overrides the palette with two colors or clears the override.
    Palette(PaletteArgs),
    /// Plays or pauses the active player.
    PlayPause,
    /// Skips to the next track.
    Next,
    /// Goes back to the previous track.
    Prev,
    /// Moves the playback position.
    Seek {
        /// The offset in seconds, for example +10 or -5.
        #[arg(allow_negative_numbers = true)]
        seconds: f64,
    },
    /// Flashes the glow.
    Flash(FlashArgs),
    /// Opens the cover viewer.
    Cover,
    /// Reads the config file again.
    Reload,
    /// Prints a shell completion script.
    Completions {
        /// The shell.
        shell: Shell,
    },
}

#[derive(Debug, Args)]
pub(crate) struct StatusArgs {
    /// Prints JSON.
    #[arg(long, conflicts_with = "format")]
    pub(crate) json: bool,
    /// Prints a template. The keys are {title} {artist} {album} {status} {color_a} {color_b}
    /// {player}. Write {{ and }} for literal braces.
    #[arg(long, value_name = "TMPL")]
    pub(crate) format: Option<String>,
}

#[derive(Debug, Args)]
pub(crate) struct WatchArgs {
    /// Prints each signal as an event JSON object.
    #[arg(long)]
    pub(crate) json: bool,
    /// Prints beat signals too.
    #[arg(long)]
    pub(crate) beats: bool,
}

#[derive(Debug, Subcommand)]
pub(crate) enum EffectsCommand {
    /// Lists the effects and where each one comes from.
    List,
    /// Validates an effect file without the daemon.
    Check {
        /// The WGSL file.
        file: PathBuf,
    },
}

#[derive(Debug, Args)]
pub(crate) struct PaletteArgs {
    /// The primary color, for example #ff4fd8.
    #[arg(required_unless_present = "clear", conflicts_with = "clear")]
    pub(crate) primary: Option<String>,
    /// The secondary color, for example #5b8cff.
    #[arg(required_unless_present = "clear", conflicts_with = "clear")]
    pub(crate) secondary: Option<String>,
    /// Removes the override.
    #[arg(long)]
    pub(crate) clear: bool,
}

#[derive(Debug, Args)]
pub(crate) struct FlashArgs {
    /// The color, for example #ffffff. Without a color the glow flashes the palette.
    pub(crate) color: Option<String>,
    /// The duration in milliseconds.
    #[arg(long, default_value_t = 450)]
    pub(crate) ms: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum Shell {
    Bash,
    Zsh,
    Fish,
}

impl From<Shell> for clap_complete::Shell {
    fn from(shell: Shell) -> Self {
        match shell {
            Shell::Bash => Self::Bash,
            Shell::Zsh => Self::Zsh,
            Shell::Fish => Self::Fish,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;
    use rstest::rstest;

    #[test]
    fn command_is_consistent() {
        Cli::command().debug_assert();
    }

    #[rstest]
    #[case(&["penumbra", "seek", "-5"])]
    #[case(&["penumbra", "seek", "+2.5"])]
    #[case(&["penumbra", "set", "glow.brightness", "-1"])]
    #[case(&["penumbra", "palette", "--clear"])]
    #[case(&["penumbra", "palette", "#fff", "#000"])]
    #[case(&["penumbra", "flash"])]
    #[case(&["penumbra", "flash", "#fff", "--ms", "100"])]
    fn accepts(#[case] args: &[&str]) {
        assert!(Cli::try_parse_from(args).is_ok(), "{args:?}");
    }

    #[rstest]
    #[case(&["penumbra", "palette"])]
    #[case(&["penumbra", "palette", "#fff"])]
    #[case(&["penumbra", "palette", "#fff", "#000", "--clear"])]
    #[case(&["penumbra", "status", "--json", "--format", "{title}"])]
    #[case(&["penumbra", "completions", "powershell"])]
    fn rejects(#[case] args: &[&str]) {
        assert!(Cli::try_parse_from(args).is_err(), "{args:?}");
    }
}
