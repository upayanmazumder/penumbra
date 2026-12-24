//! The viewer window: winit events, keys and the frame loop.

use std::sync::Arc;
use std::time::Instant;

use anyhow::Context;
use penumbra_render::cover::CoverFrame;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy, OwnedDisplayHandle};
use winit::keyboard::ModifiersState;
use winit::platform::wayland::{ActiveEventLoopExtWayland, WindowAttributesExtWayland};
use winit::platform::x11::WindowAttributesExtX11;
use winit::window::{Fullscreen, UserAttentionType, Window, WindowAttributes, WindowId};

use crate::bus::Command;
use crate::keys::{self, Action};
use crate::monitor;
use crate::state::{Update, ViewState};
use crate::surface::Surface;

/// The app id on Wayland and the class on X11.
const APP_ID: &str = "dev.upayan.Penumbra.Cover";

/// The size of the window with `--windowed`.
const WINDOWED_SIZE: PhysicalSize<u32> = PhysicalSize::new(1280, 720);

/// Runs the window until it closes.
pub(crate) fn run(
    runtime: &tokio::runtime::Runtime,
    windowed: bool,
    state: ViewState,
    updates: UnboundedReceiver<Update>,
    commands: UnboundedSender<Command>,
) -> anyhow::Result<()> {
    let event_loop = EventLoop::<Update>::with_user_event()
        .build()
        .context("cannot open the display")?;
    runtime.spawn(forward(updates, event_loop.create_proxy()));
    let mut app = App {
        windowed,
        display: event_loop.owned_display_handle(),
        window: None,
        surface: None,
        state,
        commands,
        modifiers: ModifiersState::empty(),
        started: Instant::now(),
        error: None,
    };
    event_loop.run_app(&mut app)?;
    app.error.map_or(Ok(()), Err)
}

/// Hands D-Bus updates to the event loop until either side closes.
async fn forward(mut updates: UnboundedReceiver<Update>, proxy: EventLoopProxy<Update>) {
    while let Some(update) = updates.recv().await {
        if proxy.send_event(update).is_err() {
            return;
        }
    }
}

struct App {
    windowed: bool,
    display: OwnedDisplayHandle,
    window: Option<Arc<Window>>,
    surface: Option<Surface>,
    state: ViewState,
    commands: UnboundedSender<Command>,
    modifiers: ModifiersState,
    started: Instant,
    error: Option<anyhow::Error>,
}

impl App {
    fn attributes(&self, event_loop: &ActiveEventLoop) -> WindowAttributes {
        let attributes = Window::default_attributes().with_title("penumbra cover");
        let attributes = if event_loop.is_wayland() {
            WindowAttributesExtWayland::with_name(attributes, APP_ID, "penumbra-cover")
        } else {
            WindowAttributesExtX11::with_name(attributes, APP_ID, "penumbra-cover")
        };
        if self.windowed {
            attributes.with_inner_size(WINDOWED_SIZE)
        } else {
            let output = monitor::under_pointer(event_loop);
            attributes.with_fullscreen(Some(Fullscreen::Borderless(output)))
        }
    }

    fn open(&mut self, event_loop: &ActiveEventLoop) -> anyhow::Result<()> {
        let window = Arc::new(event_loop.create_window(self.attributes(event_loop))?);
        let surface = Surface::new(self.display.clone(), Arc::clone(&window))?;
        window.request_redraw();
        self.window = Some(window);
        self.surface = Some(surface);
        Ok(())
    }

    fn fail(&mut self, event_loop: &ActiveEventLoop, err: anyhow::Error) {
        self.error = Some(err);
        event_loop.exit();
    }

    fn send(&self, command: Command) {
        let _ = self.commands.send(command);
    }

    fn act(&mut self, event_loop: &ActiveEventLoop, action: Action) {
        match action {
            Action::PlayPause => self.send(Command::PlayPause),
            Action::Seek(offset) => self.send(Command::Seek(offset)),
            Action::Previous => self.send(Command::Previous),
            Action::Next => self.send(Command::Next),
            Action::NextStyle => {
                let style = self.state.cycle_style();
                self.send(Command::SaveStyle(style));
            }
            Action::ToggleFullscreen => {
                if let Some(window) = &self.window {
                    let next = match window.fullscreen() {
                        Some(_) => None,
                        None => Some(Fullscreen::Borderless(window.current_monitor())),
                    };
                    window.set_fullscreen(next);
                }
            }
            Action::Quit => event_loop.exit(),
        }
    }

    fn raise(&self) {
        if let Some(window) = &self.window {
            window.set_minimized(false);
            window.focus_window();
            window.request_user_attention(Some(UserAttentionType::Informational));
        }
    }

    fn draw(&mut self) -> anyhow::Result<()> {
        let (Some(window), Some(surface)) = (&self.window, &mut self.surface) else {
            return Ok(());
        };
        let now = Instant::now();
        let (renderer, gpu) = surface.renderer();
        self.state.sync(renderer, gpu);
        let frame = CoverFrame {
            time: now.saturating_duration_since(self.started).as_secs_f32(),
            beat: self.state.beat.level(now),
        };
        surface.draw(window, self.state.scene(), &frame)?;
        window.request_redraw();
        Ok(())
    }
}

impl ApplicationHandler<Update> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_none()
            && let Err(err) = self.open(event_loop)
        {
            self.fail(event_loop, err);
        }
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, update: Update) {
        match update {
            Update::Raise => self.raise(),
            update => self.state.apply(update, Instant::now()),
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if let Some(surface) = &mut self.surface {
                    surface.resize(size.width, size.height);
                }
            }
            WindowEvent::ModifiersChanged(modifiers) => self.modifiers = modifiers.state(),
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                let shift = self.modifiers.shift_key();
                if let Some(action) = keys::action(&event.logical_key, shift, event.repeat) {
                    self.act(event_loop, action);
                }
            }
            WindowEvent::RedrawRequested => {
                if let Err(err) = self.draw() {
                    self.fail(event_loop, err);
                }
            }
            _ => {}
        }
    }
}
