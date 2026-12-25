//! The unlock flow: typing, checking and the wrong-password message.
//!
//! The flow calls [`Unlocker::unlock`] only for an `Ok` result of a check that it started.

use std::time::{Duration, Instant};

use zeroize::Zeroizing;

use crate::auth::AuthError;
use crate::password::Password;

/// How long "Wrong password" shows.
pub(crate) const WRONG_FOR: Duration = Duration::from_secs(2);

/// Ends the session lock.
pub(crate) trait Unlocker {
    fn unlock(&mut self);
}

/// One key press, as the flow sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Input<'a> {
    Text(&'a str),
    Backspace,
    Clear,
    Enter,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Phase {
    Typing,
    Checking,
    Unlocked,
}

/// The state of the password field.
#[derive(Debug)]
pub(crate) struct Flow {
    password: Password,
    phase: Phase,
    wrong_until: Option<Instant>,
}

impl Default for Flow {
    fn default() -> Self {
        Self {
            password: Password::default(),
            phase: Phase::Typing,
            wrong_until: None,
        }
    }
}

impl Flow {
    /// Applies a key. Returns the password when Enter starts a check.
    pub(crate) fn key(&mut self, input: Input<'_>) -> Option<Zeroizing<String>> {
        if self.phase != Phase::Typing {
            return None;
        }
        match input {
            Input::Text(text) => {
                self.password.push(text);
            }
            Input::Backspace => self.password.pop(),
            Input::Clear => self.password.clear(),
            Input::Enter if !self.password.is_empty() => {
                self.phase = Phase::Checking;
                self.wrong_until = None;
                return Some(self.password.take());
            }
            Input::Enter => {}
        }
        None
    }

    /// Takes the result of a check. Unlocks only on `Ok` while a check runs.
    pub(crate) fn finish(
        &mut self,
        result: Result<(), AuthError>,
        now: Instant,
        unlocker: &mut impl Unlocker,
    ) {
        if self.phase != Phase::Checking {
            return;
        }
        match result {
            Ok(()) => {
                self.phase = Phase::Unlocked;
                unlocker.unlock();
            }
            Err(_) => {
                self.phase = Phase::Typing;
                self.wrong_until = Some(now + WRONG_FOR);
            }
        }
    }

    pub(crate) fn phase(&self) -> Phase {
        self.phase
    }

    /// The number of dots to show.
    pub(crate) fn dots(&self) -> usize {
        self.password.chars()
    }

    /// True while "Wrong password" shows.
    pub(crate) fn shows_wrong(&self, now: Instant) -> bool {
        self.wrong_until.is_some_and(|until| now < until)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::mpsc;

    use rstest::rstest;

    use super::*;
    use crate::auth::{Authenticator, spawn_check};

    #[derive(Default)]
    struct CountingUnlocker(usize);

    impl Unlocker for CountingUnlocker {
        fn unlock(&mut self) {
            self.0 += 1;
        }
    }

    /// Accepts only `right` for user `me`, and fails in the given way otherwise.
    struct FakeAuth {
        fail: fn() -> AuthError,
    }

    impl Authenticator for FakeAuth {
        fn authenticate(&self, user: &str, password: &str) -> Result<(), AuthError> {
            if user == "me" && password == "right" {
                Ok(())
            } else {
                Err((self.fail)())
            }
        }
    }

    fn type_and_check(flow: &mut Flow, text: &str, fail: fn() -> AuthError) -> CountingUnlocker {
        for c in text.chars() {
            let mut buf = [0; 4];
            assert!(flow.key(Input::Text(c.encode_utf8(&mut buf))).is_none());
        }
        let password = flow.key(Input::Enter).unwrap();
        assert_eq!(flow.phase(), Phase::Checking);
        let (tx, rx) = mpsc::channel();
        spawn_check(
            Arc::new(FakeAuth { fail }),
            "me".to_owned(),
            password,
            move |r| {
                let _ = tx.send(r);
            },
        );
        let mut unlocker = CountingUnlocker::default();
        flow.finish(rx.recv().unwrap(), Instant::now(), &mut unlocker);
        unlocker
    }

    #[rstest]
    #[case::rejected(|| AuthError::Rejected)]
    #[case::pam_error(|| AuthError::Pam("conversation failed".to_owned()))]
    #[case::spawn_error(|| AuthError::Spawn("no threads".to_owned()))]
    fn a_failed_check_never_unlocks(#[case] fail: fn() -> AuthError) {
        let mut flow = Flow::default();
        let unlocker = type_and_check(&mut flow, "wrong", fail);
        assert_eq!(unlocker.0, 0);
        assert_eq!(flow.phase(), Phase::Typing);
        assert_eq!(flow.dots(), 0);
        assert!(flow.shows_wrong(Instant::now()));
        assert!(!flow.shows_wrong(Instant::now() + WRONG_FOR));
    }

    #[test]
    fn the_right_password_unlocks_once() {
        let mut flow = Flow::default();
        let unlocker = type_and_check(&mut flow, "right", || AuthError::Rejected);
        assert_eq!(unlocker.0, 1);
        assert_eq!(flow.phase(), Phase::Unlocked);
        assert!(flow.key(Input::Text("x")).is_none());
        let mut again = CountingUnlocker::default();
        flow.finish(Ok(()), Instant::now(), &mut again);
        assert_eq!(again.0, 0);
    }

    #[test]
    fn a_result_without_a_check_never_unlocks() {
        let mut flow = Flow::default();
        let mut unlocker = CountingUnlocker::default();
        flow.finish(Ok(()), Instant::now(), &mut unlocker);
        assert_eq!(unlocker.0, 0);
        assert_eq!(flow.phase(), Phase::Typing);
    }

    #[test]
    fn a_new_check_hides_the_last_failure() {
        let mut flow = Flow::default();
        type_and_check(&mut flow, "wrong", || AuthError::Rejected);
        assert!(flow.shows_wrong(Instant::now()));
        flow.key(Input::Text("again"));
        assert!(flow.key(Input::Enter).is_some());
        assert!(!flow.shows_wrong(Instant::now()));
    }

    #[test]
    fn edits_and_ignores_keys_while_checking() {
        let mut flow = Flow::default();
        assert!(flow.key(Input::Enter).is_none());
        flow.key(Input::Text("ab"));
        flow.key(Input::Backspace);
        assert_eq!(flow.dots(), 1);
        flow.key(Input::Clear);
        assert_eq!(flow.dots(), 0);
        flow.key(Input::Text("a"));
        assert!(flow.key(Input::Enter).is_some());
        flow.key(Input::Text("b"));
        assert_eq!(flow.dots(), 0);
        assert!(flow.key(Input::Enter).is_none());
    }
}
