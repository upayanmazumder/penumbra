//! The volume of the default sink through PulseAudio.
//!
//! The volume is linear. `1.0` is the normal volume of 100 %.

use std::cell::RefCell;
use std::rc::Rc;

use libpulse_binding::callbacks::ListResult;
use libpulse_binding::context::{Context, FlagSet, State};
use libpulse_binding::mainloop::standard::{IterateResult, Mainloop};
use libpulse_binding::operation::{Operation, State as OperationState};
use libpulse_binding::volume::{ChannelVolumes, Volume};

use crate::error::AudioError;

const DEFAULT_SINK: &str = "@DEFAULT_SINK@";

struct Connection {
    mainloop: Mainloop,
    context: Context,
}

impl Connection {
    fn open() -> Result<Self, AudioError> {
        let mut mainloop = Mainloop::new().ok_or_else(|| fail("could not create the main loop"))?;
        let mut context = Context::new(&mainloop, "penumbra")
            .ok_or_else(|| fail("could not create the context"))?;
        context
            .connect(None, FlagSet::NOFLAGS, None)
            .map_err(|error| fail(&format!("could not connect: {error}")))?;
        loop {
            iterate(&mut mainloop)?;
            match context.get_state() {
                State::Ready => break,
                State::Failed | State::Terminated => {
                    return Err(fail("the server refused the connection"));
                }
                _ => {}
            }
        }
        Ok(Self { mainloop, context })
    }

    fn wait<T: ?Sized>(&mut self, operation: &Operation<T>) -> Result<(), AudioError> {
        while operation.get_state() == OperationState::Running {
            iterate(&mut self.mainloop)?;
        }
        match operation.get_state() {
            OperationState::Done => Ok(()),
            _ => Err(fail("the server cancelled the request")),
        }
    }

    fn default_sink_volume(&mut self) -> Result<ChannelVolumes, AudioError> {
        let found = Rc::new(RefCell::new(None));
        let slot = Rc::clone(&found);
        let operation =
            self.context
                .introspect()
                .get_sink_info_by_name(DEFAULT_SINK, move |result| {
                    if let ListResult::Item(info) = result {
                        *slot.borrow_mut() = Some(info.volume);
                    }
                });
        self.wait(&operation)?;
        found
            .borrow_mut()
            .take()
            .ok_or_else(|| fail("there is no default sink"))
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.context.disconnect();
    }
}

fn fail(message: &str) -> AudioError {
    AudioError::Volume(message.to_owned())
}

fn iterate(mainloop: &mut Mainloop) -> Result<(), AudioError> {
    match mainloop.iterate(true) {
        IterateResult::Success(_) => Ok(()),
        IterateResult::Quit(_) => Err(fail("the main loop quit")),
        IterateResult::Err(error) => Err(fail(&format!("{error}"))),
    }
}

pub(crate) fn to_linear(volume: Volume) -> f32 {
    volume.0 as f32 / Volume::NORMAL.0 as f32
}

pub(crate) fn from_linear(linear: f32) -> Volume {
    let linear = if linear.is_finite() {
        linear.clamp(0.0, 1.0)
    } else {
        0.0
    };
    Volume((linear * Volume::NORMAL.0 as f32).round() as u32)
}

/// Reads the average volume of the default sink.
pub fn get_default_sink_volume() -> Result<f32, AudioError> {
    let mut connection = Connection::open()?;
    Ok(to_linear(connection.default_sink_volume()?.avg()))
}

/// Sets every channel of the default sink to `volume`, clamped to `0.0..=1.0`.
pub fn set_default_sink_volume(volume: f32) -> Result<(), AudioError> {
    let mut connection = Connection::open()?;
    let mut channels = connection.default_sink_volume()?;
    let count = channels.len();
    channels.set(count, from_linear(volume));
    let succeeded = Rc::new(RefCell::new(false));
    let slot = Rc::clone(&succeeded);
    let operation = connection.context.introspect().set_sink_volume_by_name(
        DEFAULT_SINK,
        &channels,
        Some(Box::new(move |success| *slot.borrow_mut() = success)),
    );
    connection.wait(&operation)?;
    if *succeeded.borrow() {
        Ok(())
    } else {
        Err(fail("the server did not set the volume"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn normal_is_one() {
        assert_eq!(to_linear(Volume::NORMAL), 1.0);
        assert_eq!(from_linear(1.0), Volume::NORMAL);
        assert_eq!(from_linear(2.0), Volume::NORMAL);
        assert_eq!(from_linear(-1.0), Volume(0));
        assert_eq!(from_linear(f32::NAN), Volume(0));
    }

    proptest! {
        #[test]
        fn round_trips(linear in 0.0f32..=1.0) {
            prop_assert!((to_linear(from_linear(linear)) - linear).abs() < 1e-4);
        }
    }
}
