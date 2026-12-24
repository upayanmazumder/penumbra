//! Writes to stdout.

use std::io::{ErrorKind, Write};

use crate::error::{Exit, Failure};

/// Prints one line and flushes it. Returns `false` when the reader closed the pipe.
pub(crate) fn line(text: &str) -> Result<bool, Failure> {
    let mut stdout = std::io::stdout().lock();
    match writeln!(stdout, "{text}").and_then(|()| stdout.flush()) {
        Ok(()) => Ok(true),
        Err(err) if err.kind() == ErrorKind::BrokenPipe => Ok(false),
        Err(err) => Err(Failure::new(
            Exit::Bus,
            format!("cannot write to stdout: {err}"),
        )),
    }
}
