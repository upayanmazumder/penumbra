//! Build tasks for penumbra. Run them with `cargo xtask <task>`.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::Context;
use clap::{Parser, Subcommand};
use clap_complete::Shell;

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

/// Writes `man/penumbra.1` and `completions/` for bash, zsh and fish under `out`.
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
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_the_man_page_and_completions() {
        let out = std::env::temp_dir().join(format!("penumbra-xtask-{}", std::process::id()));
        let written = dist_assets(&out).unwrap();
        let names: Vec<_> = written
            .iter()
            .map(|path| {
                path.strip_prefix(&out)
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        assert_eq!(
            names,
            [
                "man/penumbra.1",
                "completions/penumbra.bash",
                "completions/_penumbra",
                "completions/penumbra.fish",
            ]
        );
        let page = fs::read_to_string(out.join("man/penumbra.1")).unwrap();
        assert!(page.contains("penumbra"), "{page}");
        assert!(page.contains("status"), "{page}");
        let fish = fs::read_to_string(out.join("completions/penumbra.fish")).unwrap();
        assert!(fish.contains("play-pause"), "{fish}");
        fs::remove_dir_all(&out).unwrap();
    }
}
