//! A thread that interrupts WASM calls that run past the time budget.

use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Instant;

use wasmtime::Engine;

enum Message {
    Arm(Instant),
    Disarm,
}

/// Bumps the engine epoch once when an armed deadline passes.
///
/// The thread waits on a channel and wakes only for messages and deadlines.
#[derive(Debug, Clone)]
pub(crate) struct Watchdog {
    tx: mpsc::Sender<Message>,
}

impl Watchdog {
    pub(crate) fn spawn(engine: Engine) -> std::io::Result<Self> {
        let (tx, rx) = mpsc::channel();
        thread::Builder::new()
            .name("penumbra-wasm-watchdog".into())
            .spawn(move || watch(&engine, &rx))?;
        Ok(Self { tx })
    }

    pub(crate) fn arm(&self, deadline: Instant) {
        let _ = self.tx.send(Message::Arm(deadline));
    }

    pub(crate) fn disarm(&self) {
        let _ = self.tx.send(Message::Disarm);
    }
}

fn watch(engine: &Engine, rx: &mpsc::Receiver<Message>) {
    let mut deadline: Option<Instant> = None;
    loop {
        let message = match deadline {
            None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
            Some(at) => rx.recv_timeout(at.saturating_duration_since(Instant::now())),
        };
        match message {
            Ok(Message::Arm(at)) => deadline = Some(at),
            Ok(Message::Disarm) => deadline = None,
            Err(RecvTimeoutError::Timeout) => {
                engine.increment_epoch();
                deadline = None;
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}
