//! PipeWire capture of the default sink.

use std::sync::Arc;

use arc_swap::ArcSwap;
use penumbra_core::AudioFrame;
use pipewire as pw;
use pw::properties::properties;
use pw::spa;
use spa::param::audio::{AudioFormat, AudioInfoRaw};
use spa::param::format::{MediaSubtype, MediaType};
use spa::param::format_utils;
use spa::pod::Pod;

use super::{AudioStream, Ready, decode_f32le, spawn, to_stereo};
use crate::analysis::Analyzer;
use crate::error::AudioError;

const RATE: u32 = 48_000;
const CHANNELS: u32 = 2;

struct Capture {
    analyzer: Analyzer,
    out: Arc<ArcSwap<AudioFrame>>,
    channels: usize,
    samples: Vec<f32>,
    stereo: Vec<f32>,
}

impl Capture {
    fn param_changed(&mut self, id: u32, param: Option<&Pod>) {
        let Some(param) = param else {
            return;
        };
        if id != spa::param::ParamType::Format.as_raw() {
            return;
        }
        let Ok((MediaType::Audio, MediaSubtype::Raw)) = format_utils::parse_format(param) else {
            return;
        };
        let mut info = AudioInfoRaw::new();
        if info.parse(param).is_ok() {
            self.channels = info.channels() as usize;
        }
    }

    fn process(&mut self, stream: &pw::stream::Stream) {
        let Some(mut buffer) = stream.dequeue_buffer() else {
            return;
        };
        let Some(data) = buffer.datas_mut().first_mut() else {
            return;
        };
        let offset = data.chunk().offset() as usize;
        let size = data.chunk().size() as usize;
        let Some(bytes) = data.data() else {
            return;
        };
        let Some(bytes) = bytes.get(offset..offset.saturating_add(size)) else {
            return;
        };
        decode_f32le(bytes, &mut self.samples);
        let frame = if self.channels == 2 {
            self.analyzer.push(&self.samples)
        } else {
            to_stereo(&self.samples, self.channels, &mut self.stereo);
            self.analyzer.push(&self.stereo)
        };
        if let Some(frame) = frame {
            self.out.store(Arc::new(frame));
        }
    }
}

pub(super) fn start(
    analyzer: Analyzer,
    out: Arc<ArcSwap<AudioFrame>>,
) -> Result<AudioStream, AudioError> {
    let (quit_tx, quit_rx) = pw::channel::channel::<()>();
    let stop = Box::new(move || {
        let _ = quit_tx.send(());
    });
    spawn("pipewire", stop, move |ready| {
        let capture = Capture {
            analyzer,
            out,
            channels: CHANNELS as usize,
            samples: Vec::new(),
            stereo: Vec::new(),
        };
        if let Err(error) = run(capture, quit_rx, &ready) {
            let _ = ready.send(Err(AudioError::PipeWire(error)));
        }
    })
}

/// The `EnumFormat` param for F32LE stereo at 48 kHz.
fn format_param() -> Result<Vec<u8>, String> {
    let mut info = AudioInfoRaw::new();
    info.set_format(AudioFormat::F32LE);
    info.set_rate(RATE);
    info.set_channels(CHANNELS);
    let mut position = [0; spa::param::audio::MAX_CHANNELS];
    position[0] = spa::sys::SPA_AUDIO_CHANNEL_FL;
    position[1] = spa::sys::SPA_AUDIO_CHANNEL_FR;
    info.set_position(position);
    let object = spa::pod::Object {
        type_: spa::utils::SpaTypes::ObjectParamFormat.as_raw(),
        id: spa::param::ParamType::EnumFormat.as_raw(),
        properties: info.into(),
    };
    spa::pod::serialize::PodSerializer::serialize(
        std::io::Cursor::new(Vec::new()),
        &spa::pod::Value::Object(object),
    )
    .map(|(cursor, _)| cursor.into_inner())
    .map_err(|error| format!("could not build the stream format: {error:?}"))
}

fn run(capture: Capture, quit_rx: pw::channel::Receiver<()>, ready: &Ready) -> Result<(), String> {
    pw::init();
    let mainloop = pw::main_loop::MainLoopRc::new(None)
        .map_err(|error| format!("could not create the main loop: {error}"))?;
    let context = pw::context::ContextRc::new(&mainloop, None)
        .map_err(|error| format!("could not create the context: {error}"))?;
    let core = context
        .connect_rc(None)
        .map_err(|error| format!("could not connect to the PipeWire daemon: {error}"))?;

    // No target object and `node.dont-reconnect = false` let the session manager
    // move the stream to the new default sink when the default changes.
    let props = properties! {
        *pw::keys::MEDIA_TYPE => "Audio",
        *pw::keys::MEDIA_CATEGORY => "Capture",
        *pw::keys::MEDIA_ROLE => "Music",
        *pw::keys::MEDIA_CLASS => "Stream/Input/Audio",
        *pw::keys::STREAM_CAPTURE_SINK => "true",
        *pw::keys::NODE_NAME => "penumbra",
        *pw::keys::NODE_DONT_RECONNECT => "false",
    };
    let stream = pw::stream::StreamBox::new(&core, "penumbra", props)
        .map_err(|error| format!("could not create the stream: {error}"))?;
    let _listener = stream
        .add_local_listener_with_user_data(capture)
        .param_changed(|_, capture, id, param| capture.param_changed(id, param))
        .process(|stream, capture| capture.process(stream))
        .register()
        .map_err(|error| format!("could not register the stream listener: {error}"))?;

    let format = format_param()?;
    let pod = Pod::from_bytes(&format).ok_or("could not parse the stream format")?;
    let mut params = [pod];
    stream
        .connect(
            spa::utils::Direction::Input,
            None,
            pw::stream::StreamFlags::AUTOCONNECT | pw::stream::StreamFlags::MAP_BUFFERS,
            &mut params,
        )
        .map_err(|error| format!("could not connect the stream: {error}"))?;

    let quit_loop = mainloop.clone();
    let _quit = quit_rx.attach(mainloop.loop_(), move |()| quit_loop.quit());
    let _ = ready.send(Ok(()));
    mainloop.run();
    Ok(())
}
