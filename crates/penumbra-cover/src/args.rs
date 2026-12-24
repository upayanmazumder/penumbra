//! Command line arguments.

use std::path::PathBuf;

use clap::Parser;

/// Shows the album cover of the playing track full screen.
#[derive(Debug, Parser)]
#[command(name = "penumbra-cover", version)]
pub(crate) struct Args {
    /// Opens a 1280×720 window instead of fullscreen.
    #[arg(long)]
    pub(crate) windowed: bool,

    /// Renders one frame into a PNG file and exits. Needs --windowed.
    #[arg(long, value_name = "PNG", requires = "windowed")]
    pub(crate) screenshot: Option<PathBuf>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screenshot_needs_windowed() {
        assert!(Args::try_parse_from(["penumbra-cover", "--screenshot", "a.png"]).is_err());
        let args = Args::try_parse_from(["penumbra-cover", "--windowed", "--screenshot", "a.png"])
            .unwrap();
        assert!(args.windowed);
        assert_eq!(args.screenshot, Some(PathBuf::from("a.png")));
    }

    #[test]
    fn no_flags_means_fullscreen() {
        let args = Args::try_parse_from(["penumbra-cover"]).unwrap();
        assert!(!args.windowed);
        assert!(args.screenshot.is_none());
    }
}
