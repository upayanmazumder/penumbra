//! The settings app component.

use penumbra_core::{Palette, Rgb};
use relm4::{Component, ComponentParts, ComponentSender, adw};
use tokio::sync::mpsc;

use crate::backend::{self, Event, Job, Snapshot};
use crate::change::Change;
use crate::pages::{Ctx, Page};
use crate::window::Widgets;

/// The two palettes of the Colors page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PaletteSlot {
    Custom,
    Fallback,
}

/// The string lists with add and remove rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ListKind {
    Prefer,
    Ignore,
    IgnoreApps,
}

/// A message from a widget.
#[derive(Debug)]
pub(crate) enum AppMsg {
    Change(Change),
    PaletteColor {
        slot: PaletteSlot,
        secondary: bool,
        color: Rgb,
    },
    Output {
        connector: String,
        on: bool,
    },
    ListAdd(ListKind, String),
    ListRemove(ListKind, usize),
    Select(Page),
    StartDaemon,
}

/// The app model.
pub(crate) struct App {
    snapshot: Snapshot,
    jobs: mpsc::UnboundedSender<Job>,
}

impl Component for App {
    type CommandOutput = Event;
    type Input = AppMsg;
    type Output = ();
    type Init = ();
    type Root = adw::ApplicationWindow;
    type Widgets = Widgets;

    fn init_root() -> Self::Root {
        adw::ApplicationWindow::builder()
            .title("penumbra Settings")
            .default_width(900)
            .default_height(640)
            .width_request(360)
            .height_request(400)
            .build()
    }

    fn init(_: (), root: Self::Root, sender: ComponentSender<Self>) -> ComponentParts<Self> {
        let widgets = Widgets::build(&root, sender.input_sender());
        let (jobs, receiver) = mpsc::unbounded_channel();
        sender.command(move |out, shutdown| {
            shutdown
                .register(backend::run(receiver, out))
                .drop_on_shutdown()
        });
        let model = Self {
            snapshot: Snapshot::default(),
            jobs,
        };
        model.rebuild(&widgets, &sender);
        widgets.select(Page::Light);
        widgets.set_online(false);
        widgets.banner.set_revealed(false);
        ComponentParts { model, widgets }
    }

    fn update_with_view(
        &mut self,
        widgets: &mut Self::Widgets,
        message: Self::Input,
        sender: ComponentSender<Self>,
        _: &Self::Root,
    ) {
        match message {
            AppMsg::Change(change) => self.apply(change),
            AppMsg::PaletteColor {
                slot,
                secondary,
                color,
            } => self.apply(self.palette_change(slot, secondary, color)),
            AppMsg::Output { connector, on } => self.apply(self.output_change(&connector, on)),
            AppMsg::ListAdd(kind, item) => {
                let mut items = self.list(kind).to_vec();
                if !items.contains(&item) {
                    items.push(item);
                    self.apply(list_change(kind, items));
                    self.rebuild(widgets, &sender);
                }
            }
            AppMsg::ListRemove(kind, index) => {
                let mut items = self.list(kind).to_vec();
                if index < items.len() {
                    items.remove(index);
                    self.apply(list_change(kind, items));
                    self.rebuild(widgets, &sender);
                }
            }
            AppMsg::Select(page) => widgets.select(page),
            AppMsg::StartDaemon => self.send(Job::Start),
        }
    }

    fn update_cmd_with_view(
        &mut self,
        widgets: &mut Self::Widgets,
        message: Self::CommandOutput,
        sender: ComponentSender<Self>,
        _: &Self::Root,
    ) {
        match message {
            Event::Online(snapshot) => {
                self.snapshot = *snapshot;
                self.rebuild(widgets, &sender);
                widgets.set_online(true);
            }
            Event::Offline => widgets.set_online(false),
            Event::Failed(text) => widgets.toast(&text),
        }
    }
}

impl App {
    /// Sends a change to the daemon and keeps the local copy in step.
    ///
    /// A change that leaves the local config equal is not sent. A change that the local
    /// check rejects still goes to the daemon, which reports the error.
    fn apply(&mut self, change: Change) {
        let before = self.snapshot.config.clone();
        if self
            .snapshot
            .config
            .set(change.key(), change.value())
            .is_ok()
            && self.snapshot.config == before
        {
            return;
        }
        self.send(Job::Set {
            key: change.key(),
            value: change.toml_text(),
        });
    }

    fn send(&self, job: Job) {
        // The task ends only when the app shuts down, so a failed send has nobody to tell.
        let _ = self.jobs.send(job);
    }

    fn rebuild(&self, widgets: &Widgets, sender: &ComponentSender<Self>) {
        let ctx = Ctx {
            snapshot: &self.snapshot,
            sender: sender.input_sender(),
        };
        let pages = Page::ALL.map(|page| (page, page.build(&ctx)));
        widgets.replace_pages(pages.into());
    }

    fn palette_change(&self, slot: PaletteSlot, secondary: bool, color: Rgb) -> Change {
        let colors = &self.snapshot.config.colors;
        let current = match slot {
            PaletteSlot::Custom => colors.custom,
            PaletteSlot::Fallback => colors.fallback,
        };
        let next = if secondary {
            Palette::new(current.primary, color)
        } else {
            Palette::new(color, current.secondary)
        };
        match slot {
            PaletteSlot::Custom => Change::CustomColors(next),
            PaletteSlot::Fallback => Change::FallbackColors(next),
        }
    }

    fn output_change(&self, connector: &str, on: bool) -> Change {
        let mut list = self.snapshot.config.outputs.list.clone();
        list.retain(|name| name != connector);
        if on {
            list.push(connector.to_owned());
        }
        Change::Outputs(list)
    }

    fn list(&self, kind: ListKind) -> &[String] {
        let config = &self.snapshot.config;
        match kind {
            ListKind::Prefer => &config.players.prefer,
            ListKind::Ignore => &config.players.ignore,
            ListKind::IgnoreApps => &config.notifications.ignore_apps,
        }
    }
}

fn list_change(kind: ListKind, items: Vec<String>) -> Change {
    match kind {
        ListKind::Prefer => Change::PreferPlayers(items),
        ListKind::Ignore => Change::IgnorePlayers(items),
        ListKind::IgnoreApps => Change::IgnoreApps(items),
    }
}
