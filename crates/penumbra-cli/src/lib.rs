//! The `penumbra` command line.
//!
//! Every daemon call goes through `penumbra-ipc`. The exit codes are 0 for success, 1 for
//! invalid input, 2 when the daemon is not running and 3 for a D-Bus error.

mod cli;
mod config;
mod daemon;
mod effects;
mod error;
mod output;
mod status;
mod template;
mod watch;

use std::process::ExitCode;

use clap::{CommandFactory, Parser};
use penumbra_core::Rgb;
use penumbra_core::config::is_valid_effect_name;

use crate::cli::{Cli, Commands, EffectsCommand, PaletteArgs, StatusArgs};
use crate::error::{Exit, Failure};
use crate::status::Snapshot;

/// Returns the command definition. `xtask` renders man pages and completions from it.
pub fn command() -> clap::Command {
    Cli::command()
}

/// Parses the arguments, runs the command and returns the exit code.
pub fn main() -> ExitCode {
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(err) => {
            let code = if err.use_stderr() {
                Exit::Invalid.code()
            } else {
                0
            };
            // A failed print of the help text leaves nothing else to report.
            let _ = err.print();
            return ExitCode::from(code);
        }
    };
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(err) => {
            return Failure::new(Exit::Bus, format!("cannot start the runtime: {err}")).report();
        }
    };
    match runtime.block_on(run(cli.command)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => failure.report(),
    }
}

async fn run(command: Commands) -> Result<(), Failure> {
    match command {
        Commands::Completions { shell } => {
            let mut command = Cli::command();
            let mut stdout = std::io::stdout();
            clap_complete::generate(
                clap_complete::Shell::from(shell),
                &mut command,
                "penumbra",
                &mut stdout,
            );
            Ok(())
        }
        Commands::Effects(EffectsCommand::Check { file }) => effects::check(&file),
        command => {
            check_input(&command)?;
            let connection = daemon::connect().await?;
            if let Commands::Watch(args) = &command {
                return watch::run(&connection, args).await;
            }
            let proxy = daemon::proxy(&connection).await?;
            call(&proxy, command).await
        }
    }
}

/// Checks the arguments that the command line can check without the daemon.
fn check_input(command: &Commands) -> Result<(), Failure> {
    match command {
        Commands::Effect { name } if !is_valid_effect_name(name) => Err(Failure::invalid(format!(
            "{name:?} is not a valid effect name"
        ))),
        Commands::Set { value, .. } => config::check_value(value),
        Commands::Palette(PaletteArgs {
            primary, secondary, ..
        }) => {
            for color in [primary, secondary].into_iter().flatten() {
                parse_color(color)?;
            }
            Ok(())
        }
        Commands::Flash(args) => match args.color.as_deref() {
            Some(color) if color != "palette" => parse_color(color).map(|_| ()),
            _ => Ok(()),
        },
        Commands::Seek { seconds } => seek_micros(*seconds).map(|_| ()),
        _ => Ok(()),
    }
}

fn parse_color(text: &str) -> Result<Rgb, Failure> {
    text.parse().map_err(Failure::invalid)
}

/// Converts signed seconds to microseconds.
fn seek_micros(seconds: f64) -> Result<i64, Failure> {
    let micros = (seconds * 1_000_000.0).round();
    // The bounds keep the cast exact. Values outside them are not useful offsets.
    if micros.is_finite() && micros.abs() < 9.0e15 {
        Ok(micros as i64)
    } else {
        Err(Failure::invalid(format!("{seconds} is not a valid offset")))
    }
}

async fn call(proxy: &penumbra_ipc::Penumbra1Proxy<'_>, command: Commands) -> Result<(), Failure> {
    match command {
        Commands::Status(args) => print_status(proxy, &args).await,
        Commands::Enable => Ok(proxy.set_enabled(true).await?),
        Commands::Disable => Ok(proxy.set_enabled(false).await?),
        Commands::Toggle => {
            let enabled = proxy.enabled().await?;
            proxy.set_enabled(!enabled).await?;
            output::line(if enabled { "disabled" } else { "enabled" })?;
            Ok(())
        }
        Commands::Effect { name } => Ok(proxy.set_effect(&name).await?),
        Commands::Effects(EffectsCommand::List) => effects::list(proxy).await,
        Commands::Set { key, value } => Ok(proxy.set_setting(&key, &value).await?),
        Commands::Get { key } => {
            let config = proxy.get_config().await?;
            let text = match key {
                Some(key) => config::lookup(&config, &key)?,
                None => config.trim_end().to_owned(),
            };
            output::line(&text)?;
            Ok(())
        }
        Commands::Palette(args) => match (args.primary, args.secondary) {
            (Some(primary), Some(secondary)) => {
                let primary = parse_color(&primary)?.to_string();
                let secondary = parse_color(&secondary)?.to_string();
                Ok(proxy.set_palette(&primary, &secondary).await?)
            }
            _ => Ok(proxy.clear_palette().await?),
        },
        Commands::PlayPause => Ok(proxy.play_pause().await?),
        Commands::Next => Ok(proxy.next().await?),
        Commands::Prev => Ok(proxy.previous().await?),
        Commands::Seek { seconds } => Ok(proxy.seek(seek_micros(seconds)?).await?),
        Commands::Flash(args) => {
            let color = match args.color.as_deref() {
                None | Some("palette") => String::new(),
                Some(color) => parse_color(color)?.to_string(),
            };
            Ok(proxy.flash(&color, args.ms).await?)
        }
        Commands::Cover => Ok(proxy.show_cover().await?),
        Commands::Reload => Ok(proxy.reload().await?),
        Commands::Watch(_) | Commands::Completions { .. } | Commands::Effects(_) => Ok(()),
    }
}

async fn print_status(
    proxy: &penumbra_ipc::Penumbra1Proxy<'_>,
    args: &StatusArgs,
) -> Result<(), Failure> {
    let snapshot = Snapshot::read(proxy).await?;
    let text = if args.json {
        snapshot.to_json()?.to_string()
    } else if let Some(template) = &args.format {
        snapshot.render(template)?
    } else {
        snapshot.lines().join("\n")
    };
    output::line(&text)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    #[rstest]
    #[case(5.0, 5_000_000)]
    #[case(-2.5, -2_500_000)]
    #[case(0.0000004, 0)]
    fn converts_seconds(#[case] seconds: f64, #[case] micros: i64) {
        assert_eq!(seek_micros(seconds).unwrap(), micros);
    }

    #[rstest]
    #[case(f64::NAN)]
    #[case(f64::INFINITY)]
    #[case(1.0e12)]
    fn rejects_offsets(#[case] seconds: f64) {
        assert!(seek_micros(seconds).is_err());
    }
}
