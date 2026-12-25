//! The sink volume, read and set on a worker thread.
//!
//! PulseAudio calls block, so the lock never makes them on its own thread. A drag sends many
//! values. The worker applies only the newest one.

use std::sync::mpsc::{Receiver, Sender, channel};

use calloop::channel::Sender as LoopSender;

/// A request to the volume worker.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum VolumeRequest {
    Read,
    Set(f32),
}

/// Starts the worker. Each answer is the current volume, or `None` when it is unknown.
pub(crate) fn spawn(answers: LoopSender<Option<f32>>) -> Sender<VolumeRequest> {
    let (tx, rx) = channel();
    let spawned = std::thread::Builder::new()
        .name("penumbra-lock-volume".to_owned())
        .spawn(move || serve(&rx, &answers));
    if let Err(err) = spawned {
        eprintln!("penumbra-lock: no volume slider: {err}");
    }
    tx
}

fn serve(requests: &Receiver<VolumeRequest>, answers: &LoopSender<Option<f32>>) {
    while let Ok(first) = requests.recv() {
        let request = newest(first, requests);
        let answer = match request {
            VolumeRequest::Read => penumbra_audio::get_default_sink_volume(),
            VolumeRequest::Set(volume) => {
                penumbra_audio::set_default_sink_volume(volume).map(|()| volume.clamp(0.0, 1.0))
            }
        };
        if answers.send(answer.ok()).is_err() {
            return;
        }
    }
}

/// Returns the newest queued request. A queued `Set` wins over a later `Read`.
fn newest(first: VolumeRequest, requests: &Receiver<VolumeRequest>) -> VolumeRequest {
    let mut newest = first;
    while let Ok(next) = requests.try_recv() {
        newest = match (newest, next) {
            (VolumeRequest::Set(volume), VolumeRequest::Read) => VolumeRequest::Set(volume),
            (_, next) => next,
        };
    }
    newest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_newest_set() {
        let (tx, rx) = channel();
        for request in [
            VolumeRequest::Set(0.2),
            VolumeRequest::Set(0.4),
            VolumeRequest::Read,
        ] {
            tx.send(request).unwrap();
        }
        assert_eq!(newest(VolumeRequest::Read, &rx), VolumeRequest::Set(0.4));
        tx.send(VolumeRequest::Read).unwrap();
        assert_eq!(
            newest(VolumeRequest::Set(0.9), &rx),
            VolumeRequest::Set(0.9)
        );
    }
}
