//! The Wayland session lock: one lock surface per output.
//!
//! The lock ends only through [`Session::unlock`], which the unlock flow calls after PAM accepts
//! the password. Every other exit, an error or a signal included, leaves the session locked.

mod handlers;
mod input;
mod view;

use std::mem::ManuallyDrop;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Context as _;
use calloop::channel::{Event as ChannelEvent, Sender as LoopSender, channel};
use calloop::signals::{Signal, Signals};
use calloop::timer::{TimeoutAction, Timer};
use calloop::{EventLoop, LoopHandle};
use penumbra_core::config::LockConfig;
use penumbra_render::Gpu;
use smithay_client_toolkit::compositor::CompositorState;
use smithay_client_toolkit::output::OutputState;
use smithay_client_toolkit::reexports::calloop_wayland_source::WaylandSource;
use smithay_client_toolkit::registry::RegistryState;
use smithay_client_toolkit::seat::SeatState;
use smithay_client_toolkit::session_lock::{SessionLock, SessionLockState};
use tokio::sync::mpsc::UnboundedSender;
use wayland_client::globals::{GlobalList, registry_queue_init};
use wayland_client::protocol::{
    wl_keyboard::WlKeyboard, wl_pointer::WlPointer, wl_seat::WlSeat, wl_surface::WlSurface,
};
use wayland_client::{Connection, QueueHandle};

use crate::auth::{AuthError, Authenticator};
use crate::draw::Fonts;
use crate::flow::{Flow, Phase, Unlocker};
use crate::layout::Show;
use crate::media::{self, Media, MediaCommand};
use crate::volume::{self, VolumeRequest};
use view::View;

/// How the lock ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// PAM accepted the password and the session is unlocked.
    Unlocked,
    /// The compositor lacks `ext-session-lock-v1`.
    Unsupported,
    /// The compositor refused the lock or ended it.
    Refused,
    /// PAM accepted the password and the lock sent the unlock request, but the roundtrip that
    /// confirms it failed.
    Unconfirmed,
}

/// Where the unlock request stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Release {
    Locked,
    /// The compositor answered the roundtrip after the unlock request.
    Confirmed,
    /// The roundtrip after the unlock request failed.
    Unconfirmed,
}

/// The inputs of [`run`].
pub(crate) struct Options {
    pub(crate) config: LockConfig,
    pub(crate) user: String,
    pub(crate) authenticator: Arc<dyn Authenticator>,
}

/// The session lock object. It is never dropped, so only [`Unlocker::unlock`] ends the lock.
pub(crate) struct Session {
    lock: Option<ManuallyDrop<SessionLock>>,
    conn: Connection,
    release: Release,
}

impl Unlocker for Session {
    fn unlock(&mut self) {
        let Some(lock) = &self.lock else {
            return;
        };
        lock.unlock();
        self.release = match self.conn.roundtrip() {
            Ok(_) => Release::Confirmed,
            Err(err) => {
                eprintln!("penumbra-lock: the compositor did not confirm the unlock: {err}");
                Release::Unconfirmed
            }
        };
    }
}

/// What the UI shows and where its requests go.
pub(crate) struct Ui {
    pub(crate) config: LockConfig,
    pub(crate) flow: Flow,
    pub(crate) media: Media,
    pub(crate) volume: Option<f32>,
    pub(crate) caps_lock: bool,
    start: Instant,
    user: String,
    authenticator: Arc<dyn Authenticator>,
    auth_tx: LoopSender<Result<(), AuthError>>,
    media_tx: UnboundedSender<MediaCommand>,
    volume_tx: std::sync::mpsc::Sender<VolumeRequest>,
}

impl Ui {
    pub(crate) fn show(&self) -> Show {
        let controls = self.config.show_controls && self.media.present;
        Show {
            track: self.media.present && !self.media.title.is_empty(),
            controls,
            slider: controls && self.volume.is_some(),
        }
    }

    pub(crate) fn seconds(&self) -> f32 {
        self.start.elapsed().as_secs_f32()
    }

    pub(crate) fn command(&self, command: MediaCommand) {
        if self.show().controls {
            let _ = self.media_tx.send(command);
        }
    }

    pub(crate) fn set_volume(&mut self, volume: f32) {
        self.volume = Some(volume);
        let _ = self.volume_tx.send(VolumeRequest::Set(volume));
    }
}

/// The calloop state.
pub(crate) struct App {
    /// First, so that every wgpu surface drops before the Wayland objects.
    views: Vec<View>,
    gpu: Gpu,
    fonts: Fonts,
    conn: Connection,
    qh: QueueHandle<App>,
    registry: RegistryState,
    outputs: OutputState,
    compositor: CompositorState,
    seat: SeatState,
    session: Session,
    /// The keyboard and the seat that owns it.
    keyboard: Option<(WlSeat, WlKeyboard)>,
    /// The pointer and the seat that owns it.
    pointer: Option<(WlSeat, WlPointer)>,
    drag: Option<WlSurface>,
    ctrl: bool,
    ui: Ui,
    outcome: Option<Outcome>,
}

/// The frame timer. Each tick draws the views whose last frame the compositor took.
const TICK: Duration = Duration::from_millis(33);

/// Locks the session and runs until it unlocks or the compositor ends the lock.
pub(crate) fn run(options: Options) -> anyhow::Result<Outcome> {
    // Signals first, so that every thread started later inherits the blocked mask.
    let signals =
        Signals::new(&[Signal::SIGTERM, Signal::SIGINT]).context("cannot watch signals")?;
    let conn = Connection::connect_to_env().context("cannot connect to the Wayland compositor")?;
    let (globals, mut queue) =
        registry_queue_init::<App>(&conn).context("cannot read the Wayland globals")?;
    if !has_session_lock(&globals) {
        return Ok(Outcome::Unsupported);
    }
    let qh = queue.handle();
    let mut event_loop: EventLoop<'static, App> =
        EventLoop::try_new().context("cannot create the event loop")?;
    let gpu = Gpu::new().context("cannot open a GPU adapter")?;
    let ui = start_ui(options, &event_loop.handle())?;
    let lock_state = SessionLockState::new(&globals, &qh);
    let mut app = App {
        views: Vec::new(),
        gpu,
        fonts: Fonts::load(),
        conn: conn.clone(),
        qh: qh.clone(),
        registry: RegistryState::new(&globals),
        outputs: OutputState::new(&globals, &qh),
        compositor: CompositorState::bind(&globals, &qh)
            .context("the compositor lacks wl_compositor")?,
        seat: SeatState::new(&globals, &qh),
        session: Session {
            lock: None,
            conn: conn.clone(),
            release: Release::Locked,
        },
        keyboard: None,
        pointer: None,
        drag: None,
        ctrl: false,
        ui,
        outcome: None,
    };
    queue
        .roundtrip(&mut app)
        .context("the first Wayland roundtrip failed")?;
    // Everything that can fail happens before the lock request.
    insert_sources(&event_loop.handle(), signals)?;
    WaylandSource::new(conn, queue)
        .insert(event_loop.handle())
        .map_err(|err| anyhow::anyhow!("cannot watch the Wayland socket: {err}"))?;
    let lock = match lock_state.lock(&qh) {
        Ok(lock) => lock,
        Err(_) => return Ok(Outcome::Unsupported),
    };
    app.session.lock = Some(ManuallyDrop::new(lock));
    app.add_views();
    while app.outcome.is_none() {
        event_loop
            .dispatch(None, &mut app)
            .context("the event loop failed")?;
    }
    let outcome = app.outcome.unwrap_or(Outcome::Refused);
    // The lock surfaces go first, then the rest of the state.
    app.views.clear();
    Ok(outcome)
}

fn has_session_lock(globals: &GlobalList) -> bool {
    globals.contents().with_list(|list| {
        list.iter()
            .any(|g| g.interface == "ext_session_lock_manager_v1")
    })
}

/// Starts the PAM channel, the bus thread and the volume thread.
fn start_ui(options: Options, handle: &LoopHandle<'static, App>) -> anyhow::Result<Ui> {
    let (auth_tx, auth_rx) = channel::<Result<(), AuthError>>();
    handle
        .insert_source(auth_rx, |event, _, app: &mut App| {
            if let ChannelEvent::Msg(result) = event {
                app.finish_check(result);
            }
        })
        .map_err(|err| anyhow::anyhow!("cannot watch the PAM worker: {err}"))?;
    let (media_tx, media_rx) = channel::<Media>();
    handle
        .insert_source(media_rx, |event, _, app: &mut App| {
            if let ChannelEvent::Msg(media) = event {
                app.set_media(media);
            }
        })
        .map_err(|err| anyhow::anyhow!("cannot watch the bus thread: {err}"))?;
    let (volume_tx, volume_rx) = channel::<Option<f32>>();
    handle
        .insert_source(volume_rx, |event, _, app: &mut App| {
            if let ChannelEvent::Msg(volume) = event {
                app.ui.volume = volume;
            }
        })
        .map_err(|err| anyhow::anyhow!("cannot watch the volume thread: {err}"))?;
    Ok(Ui {
        config: options.config,
        flow: Flow::default(),
        media: Media::default(),
        volume: None,
        caps_lock: false,
        start: Instant::now(),
        user: options.user,
        authenticator: options.authenticator,
        auth_tx,
        media_tx: media::spawn(media_tx),
        volume_tx: volume::spawn(volume_tx),
    })
}

fn insert_sources(handle: &LoopHandle<'static, App>, signals: Signals) -> anyhow::Result<()> {
    handle
        .insert_source(signals, |event, _, _| {
            // Exit at once and leave the session locked. No destructor runs.
            let code = match event.signal() {
                Signal::SIGINT => 130,
                _ => 143,
            };
            std::process::exit(code);
        })
        .map_err(|err| anyhow::anyhow!("cannot watch signals: {err}"))?;
    handle
        .insert_source(Timer::from_duration(TICK), |_, _, app: &mut App| {
            app.tick();
            TimeoutAction::ToDuration(TICK)
        })
        .map_err(|err| anyhow::anyhow!("cannot start the frame timer: {err}"))?;
    Ok(())
}

impl App {
    fn finish_check(&mut self, result: Result<(), AuthError>) {
        if let Err(err) = &result
            && !matches!(err, AuthError::Rejected)
        {
            eprintln!("penumbra-lock: {err}");
        }
        self.ui
            .flow
            .finish(result, Instant::now(), &mut self.session);
        if self.ui.flow.phase() != Phase::Unlocked {
            return;
        }
        self.outcome = match self.session.release {
            Release::Confirmed => Some(Outcome::Unlocked),
            Release::Unconfirmed => Some(Outcome::Unconfirmed),
            Release::Locked => None,
        };
    }

    fn set_media(&mut self, media: Media) {
        if !media.present {
            self.drag = None;
        }
        if media.present && !self.ui.media.present {
            let _ = self.ui.volume_tx.send(VolumeRequest::Read);
        }
        if !media.present {
            self.ui.volume = None;
        }
        self.ui.media = media;
    }

    /// Starts a password check on a worker thread.
    fn submit(&mut self, password: zeroize::Zeroizing<String>) {
        let tx = self.ui.auth_tx.clone();
        crate::auth::spawn_check(
            Arc::clone(&self.ui.authenticator),
            self.ui.user.clone(),
            password,
            move |result| {
                let _ = tx.send(result);
            },
        );
    }

    /// Draws every view whose last frame the compositor took.
    fn tick(&mut self) {
        let show = self.ui.show();
        for i in 0..self.views.len() {
            if let Err(err) = self.draw(i, show) {
                eprintln!("penumbra-lock: cannot draw: {err:#}");
            }
        }
    }
}
