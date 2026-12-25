//! `penumbra-lock`: a Wayland screen locker with the cover styles of penumbra.
//!
//! Exit codes: 0 unlocked, 1 error or an unconfirmed unlock, 2 the compositor lacks
//! `ext-session-lock-v1`, 3 the compositor refused the lock. SIGTERM and SIGINT exit with
//! 143 and 130 and leave the session locked.

mod auth;
mod clock;
mod draw;
mod flow;
mod layout;
mod media;
mod password;
mod volume;
mod wayland;

use std::process::ExitCode;
use std::sync::Arc;

use clap::Parser;
use penumbra_core::Config;
use penumbra_core::config::LockConfig;

use crate::wayland::Outcome;

/// Locks the Wayland session until the user's password unlocks it.
#[derive(Debug, Parser)]
#[command(name = "penumbra-lock", version, about)]
struct Args {
    /// The PAM service. CI uses a test service.
    #[arg(long, hide = true, default_value = auth::SERVICE)]
    pam_service: String,
}

fn main() -> ExitCode {
    // A panic aborts at once, so no unwinding code runs while the session is locked.
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        default_hook(info);
        std::process::abort();
    }));
    let args = Args::parse();
    match start(&args) {
        Ok(Outcome::Unlocked) => ExitCode::SUCCESS,
        Ok(Outcome::Unsupported) => {
            eprintln!("penumbra-lock: the compositor does not support ext-session-lock-v1");
            ExitCode::from(2)
        }
        Ok(Outcome::Refused) => ExitCode::from(3),
        Ok(Outcome::Unconfirmed) => {
            eprintln!(
                "penumbra-lock: sent the unlock request but the compositor did not confirm it"
            );
            ExitCode::FAILURE
        }
        Err(err) => {
            eprintln!("penumbra-lock: {err:#}");
            ExitCode::FAILURE
        }
    }
}

fn start(args: &Args) -> anyhow::Result<Outcome> {
    let user = auth::current_user()?;
    wayland::run(wayland::Options {
        config: load_config(),
        user,
        authenticator: Arc::new(auth::Pam::new(&args.pam_service)),
    })
}

/// Reads `[lock]` from the config file.
///
/// A missing file gives the defaults. A broken file gives the defaults without controls, so that
/// a typo never turns on controls that the user turned off.
fn load_config() -> LockConfig {
    let broken = |reason: String| {
        eprintln!("penumbra-lock: using the default config without controls: {reason}");
        LockConfig {
            show_controls: false,
            ..LockConfig::default()
        }
    };
    let path = match penumbra_core::paths::config_file() {
        Ok(path) => path,
        Err(err) => return broken(err.to_string()),
    };
    match std::fs::read_to_string(&path) {
        Ok(text) => match Config::from_toml_str(&text) {
            Ok(config) => config.lock,
            Err(err) => broken(format!("{}: {err}", path.display())),
        },
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => LockConfig::default(),
        Err(err) => broken(format!("{}: {err}", path.display())),
    }
}
