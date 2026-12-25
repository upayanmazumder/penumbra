//! Password checks through PAM.
//!
//! [`Authenticator`] hides PAM so that tests can inject a fake. [`spawn_check`] runs a check on
//! a worker thread so that the lock keeps drawing while PAM works.

use std::ffi::{CStr, CString};
use std::sync::Arc;

use pam_client::{ConversationHandler, ErrorCode, Flag};
use zeroize::Zeroizing;

/// The default PAM service.
pub(crate) const SERVICE: &str = "penumbra-lock";

/// Why a password check failed.
#[derive(Debug, thiserror::Error)]
pub(crate) enum AuthError {
    /// PAM rejected the password.
    #[error("the password is wrong")]
    Rejected,
    /// PAM could not run the check.
    #[error("PAM failed: {0}")]
    Pam(String),
    /// The check could not start.
    #[error("cannot start the password check: {0}")]
    Spawn(String),
}

/// Checks a password for a user.
pub(crate) trait Authenticator: Send + Sync {
    /// Returns `Ok` only when the password is right.
    fn authenticate(&self, user: &str, password: &str) -> Result<(), AuthError>;
}

/// The PAM authenticator.
#[derive(Debug, Clone)]
pub(crate) struct Pam {
    service: String,
}

impl Pam {
    pub(crate) fn new(service: &str) -> Self {
        Self {
            service: service.to_owned(),
        }
    }
}

impl Authenticator for Pam {
    fn authenticate(&self, user: &str, password: &str) -> Result<(), AuthError> {
        let conversation = Conversation {
            user: user.to_owned(),
            password: Zeroizing::new(password.to_owned()),
        };
        let mut context = pam_client::Context::new(&self.service, Some(user), conversation)
            .map_err(|err| AuthError::Pam(err.to_string()))?;
        match context.authenticate(Flag::DISALLOW_NULL_AUTHTOK) {
            Ok(()) => Ok(()),
            Err(err) if is_rejection(err.code()) => Err(AuthError::Rejected),
            Err(err) => Err(AuthError::Pam(err.to_string())),
        }
    }
}

fn is_rejection(code: ErrorCode) -> bool {
    matches!(
        code,
        ErrorCode::AUTH_ERR
            | ErrorCode::USER_UNKNOWN
            | ErrorCode::MAXTRIES
            | ErrorCode::CRED_INSUFFICIENT
            | ErrorCode::PERM_DENIED
    )
}

/// Answers PAM prompts with the user name and the password.
struct Conversation {
    user: String,
    password: Zeroizing<String>,
}

impl ConversationHandler for Conversation {
    fn prompt_echo_on(&mut self, _prompt: &CStr) -> Result<CString, ErrorCode> {
        CString::new(self.user.as_bytes()).map_err(|_| ErrorCode::CONV_ERR)
    }

    fn prompt_echo_off(&mut self, _prompt: &CStr) -> Result<CString, ErrorCode> {
        CString::new(self.password.as_bytes()).map_err(|_| ErrorCode::CONV_ERR)
    }

    fn text_info(&mut self, _msg: &CStr) {}

    fn error_msg(&mut self, _msg: &CStr) {}
}

/// Runs one check on a worker thread and passes the result to `done`.
pub(crate) fn spawn_check<F>(
    authenticator: Arc<dyn Authenticator>,
    user: String,
    password: Zeroizing<String>,
    done: F,
) where
    F: FnOnce(Result<(), AuthError>) + Send + 'static,
{
    let (done_tx, done_rx) = std::sync::mpsc::sync_channel::<F>(1);
    let spawned = std::thread::Builder::new()
        .name("penumbra-lock-pam".to_owned())
        .spawn(move || {
            let result = authenticator.authenticate(&user, &password);
            drop(password);
            if let Ok(done) = done_rx.recv() {
                done(result);
            }
        });
    match spawned {
        Ok(_) => {
            let _ = done_tx.send(done);
        }
        Err(err) => done(Err(AuthError::Spawn(err.to_string()))),
    }
}

/// Returns the name of the user that runs this process.
pub(crate) fn current_user() -> anyhow::Result<String> {
    let name = uzers::get_current_username().ok_or_else(|| {
        anyhow::anyhow!("cannot find the name of user {}", uzers::get_current_uid())
    })?;
    name.into_string()
        .map_err(|_| anyhow::anyhow!("the user name is not UTF-8"))
}
