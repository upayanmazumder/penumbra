//! Build tasks for penumbra. Run them with `cargo xtask <task>`.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::Context;
use clap::{Parser, Subcommand};
use clap_complete::Shell;
use penumbra_core::Config;
use toml_edit::DocumentMut;

/// Range and choice notes for `config.toml`. The values follow `docs/spec/config.md`.
const NOTES: &[(&str, &str)] = &[
    (
        "effect",
        "built-in (glow, spectrum, breathe) or a file stem in effects/. Pattern ^[a-z0-9][a-z0-9_-]{0,63}$",
    ),
    ("glow.mode", "solid | gradient"),
    ("glow.motion", "beat | static | breathe"),
    ("glow.thickness", "px, 1..=64"),
    ("glow.spread", "px, 0..=256"),
    ("glow.brightness", "0.0..=2.0"),
    ("glow.corner_radius", "px, 0..=64"),
    ("glow.beat_decay_ms", "50..=2000"),
    ("glow.gradient_speed", "turns per second, 0.0..=1.0"),
    ("colors.source", "album | custom"),
    ("audio.source", "auto | pipewire | pulse | synthetic"),
    ("audio.sensitivity", "0.1..=4.0"),
    ("audio.synthetic_bpm", "30..=300"),
    ("outputs.mode", "all | list"),
    (
        "outputs.list",
        r#"connector names, for example "eDP-1". Must be non-empty when mode = "list""#,
    ),
    (
        "players.prefer",
        r#"globs on the bus name suffix, in priority order, for example "spotify""#,
    ),
    ("players.ignore", r#"globs, for example "firefox*""#),
    ("behavior.idle_timeout_ms", "0..=60000"),
    ("behavior.fade_ms", "0..=5000"),
    ("notifications.color", "palette | #rrggbb"),
    ("notifications.duration_ms", "50..=5000"),
    ("cover.style", "original | dots | ascii | poster | mosaic"),
    ("lock.style", "original | dots | ascii | poster | mosaic"),
    (
        "lock.clock_format",
        "chrono format, must format without error",
    ),
    ("plugins.hook_timeout_ms", "100..=60000"),
    ("plugins.call_budget_ms", "1..=1000"),
];

/// Renders the default config with a note on each key that has a range or a choice.
fn default_config() -> anyhow::Result<String> {
    let mut document: DocumentMut = Config::default()
        .to_toml_string()
        .parse()
        .context("cannot parse the default config")?;
    for (path, note) in NOTES {
        let mut item = document.as_item_mut();
        for key in path.split('.') {
            item = item
                .get_mut(key)
                .with_context(|| format!("the default config has no key {path}"))?;
        }
        item.as_value_mut()
            .with_context(|| format!("{path} is not a value"))?
            .decor_mut()
            .set_suffix(format!(" # {note}"));
    }
    Ok(document.to_string())
}

#[derive(Debug, Parser)]
#[command(name = "xtask", about = "Runs penumbra build tasks")]
struct Args {
    #[command(subcommand)]
    task: Task,
}

#[derive(Debug, Subcommand)]
enum Task {
    /// Writes the man page and the shell completions of `penumbra`.
    DistAssets {
        /// The output directory.
        #[arg(long)]
        out: PathBuf,
    },
}

fn main() -> anyhow::Result<()> {
    match Args::parse().task {
        Task::DistAssets { out } => {
            let written = dist_assets(&out)?;
            for path in written {
                println!("wrote {}", path.display());
            }
            Ok(())
        }
    }
}

/// Writes `man/penumbra.1`, `completions/` for bash, zsh and fish, and `config.toml` under `out`.
///
/// Returns the written files.
fn dist_assets(out: &Path) -> anyhow::Result<Vec<PathBuf>> {
    let mut command = penumbra_cli::command();
    let mut written = Vec::new();

    let man_dir = out.join("man");
    fs::create_dir_all(&man_dir).with_context(|| format!("cannot create {}", man_dir.display()))?;
    let mut page = Vec::new();
    clap_mangen::Man::new(command.clone())
        .render(&mut page)
        .context("cannot render the man page")?;
    let man_page = man_dir.join("penumbra.1");
    fs::write(&man_page, page).with_context(|| format!("cannot write {}", man_page.display()))?;
    written.push(man_page);

    let completions = out.join("completions");
    fs::create_dir_all(&completions)
        .with_context(|| format!("cannot create {}", completions.display()))?;
    for shell in [Shell::Bash, Shell::Zsh, Shell::Fish] {
        let path = clap_complete::generate_to(shell, &mut command, "penumbra", &completions)
            .with_context(|| format!("cannot write the {shell} completions"))?;
        written.push(path);
    }

    let config = out.join("config.toml");
    fs::write(&config, default_config()?)
        .with_context(|| format!("cannot write {}", config.display()))?;
    written.push(config);
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;
    use penumbra_core::Config;
    use toml_edit::DocumentMut;

    #[test]
    fn writes_the_man_page_and_completions() -> anyhow::Result<()> {
        let out = tempfile::tempdir()?;
        let written = dist_assets(out.path())?;
        let names = written
            .iter()
            .map(|path| path.strip_prefix(out.path()).map(Path::to_string_lossy))
            .collect::<Result<Vec<_>, _>>()?;
        assert_eq!(
            names,
            [
                "man/penumbra.1",
                "completions/penumbra.bash",
                "completions/_penumbra",
                "completions/penumbra.fish",
                "config.toml",
            ]
        );
        let page = fs::read_to_string(out.path().join("man/penumbra.1"))?;
        assert!(page.contains("penumbra"), "{page}");
        assert!(page.contains("status"), "{page}");
        let fish = fs::read_to_string(out.path().join("completions/penumbra.fish"))?;
        assert!(fish.contains("play-pause"), "{fish}");
        Ok(())
    }

    #[test]
    fn generated_config_loads_as_defaults() -> anyhow::Result<()> {
        let out = tempfile::tempdir()?;
        dist_assets(out.path())?;

        let text = fs::read_to_string(out.path().join("config.toml"))?;
        assert_eq!(Config::from_toml_str(&text)?, Config::default());
        Ok(())
    }

    #[test]
    fn generated_config_preserves_annotations_on_their_keys() -> anyhow::Result<()> {
        let out = tempfile::tempdir()?;
        dist_assets(out.path())?;

        let config: DocumentMut = fs::read_to_string(out.path().join("config.toml"))?.parse()?;
        for (item, annotation) in [
            (&config["glow"]["mode"], "# solid | gradient"),
            (&config["glow"]["thickness"], "# px, 1..=64"),
            (&config["outputs"]["mode"], "# all | list"),
            (
                &config["outputs"]["list"],
                r#"# connector names, for example "eDP-1". Must be non-empty when mode = "list""#,
            ),
            (&config["notifications"]["color"], "# palette | #rrggbb"),
        ] {
            let suffix = item
                .as_value()
                .and_then(|value| value.decor().suffix())
                .and_then(toml_edit::RawString::as_str)
                .map(str::trim);
            assert_eq!(suffix, Some(annotation));
        }
        Ok(())
    }
}
