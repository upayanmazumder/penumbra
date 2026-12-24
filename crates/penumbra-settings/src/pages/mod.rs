//! The pages of the settings window.

use relm4::adw::prelude::*;
use relm4::{Sender, adw};

use crate::app::AppMsg;
use crate::backend::Snapshot;
use crate::change::Change;

mod about;
mod behavior;
mod colors;
mod cover;
mod displays;
mod light;
mod players;
mod plugins;

/// What a page builder needs.
pub(crate) struct Ctx<'a> {
    pub(crate) snapshot: &'a Snapshot,
    pub(crate) sender: &'a Sender<AppMsg>,
}

impl Ctx<'_> {
    /// Returns a closure that sends a change built from a widget value.
    pub(crate) fn emit<T>(&self, make: impl Fn(T) -> Change + 'static) -> impl Fn(T) + 'static {
        let sender = self.sender.clone();
        move |value| sender.emit(AppMsg::Change(make(value)))
    }

    /// Returns a closure that sends any message built from a widget value.
    pub(crate) fn send<T>(&self, make: impl Fn(T) -> AppMsg + 'static) -> impl Fn(T) + 'static {
        let sender = self.sender.clone();
        move |value| sender.emit(make(value))
    }
}

/// One page of the sidebar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Page {
    Light,
    Colors,
    Displays,
    Players,
    Behavior,
    Cover,
    Plugins,
    About,
}

impl Page {
    /// Every page in sidebar order.
    pub(crate) const ALL: [Self; 8] = [
        Self::Light,
        Self::Colors,
        Self::Displays,
        Self::Players,
        Self::Behavior,
        Self::Cover,
        Self::Plugins,
        Self::About,
    ];

    /// Returns the stack name of the page.
    pub(crate) const fn id(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Colors => "colors",
            Self::Displays => "displays",
            Self::Players => "players",
            Self::Behavior => "behavior",
            Self::Cover => "cover",
            Self::Plugins => "plugins",
            Self::About => "about",
        }
    }

    /// Returns the sidebar title.
    pub(crate) const fn title(self) -> &'static str {
        match self {
            Self::Light => "Light",
            Self::Colors => "Colors",
            Self::Displays => "Displays",
            Self::Players => "Players",
            Self::Behavior => "Behavior",
            Self::Cover => "Cover and lock",
            Self::Plugins => "Plugins",
            Self::About => "About",
        }
    }

    /// Returns the sidebar icon.
    pub(crate) const fn icon(self) -> &'static str {
        match self {
            Self::Light => "display-brightness-symbolic",
            Self::Colors => "applications-graphics-symbolic",
            Self::Displays => "video-display-symbolic",
            Self::Players => "multimedia-player-symbolic",
            Self::Behavior => "preferences-system-symbolic",
            Self::Cover => "image-x-generic-symbolic",
            Self::Plugins => "application-x-addon-symbolic",
            Self::About => "help-about-symbolic",
        }
    }

    /// Builds the page from the snapshot.
    pub(crate) fn build(self, ctx: &Ctx<'_>) -> adw::PreferencesPage {
        let groups = match self {
            Self::Light => light::groups(ctx),
            Self::Colors => colors::groups(ctx),
            Self::Displays => displays::groups(ctx),
            Self::Players => players::groups(ctx),
            Self::Behavior => behavior::groups(ctx),
            Self::Cover => cover::groups(ctx),
            Self::Plugins => plugins::groups(ctx),
            Self::About => about::groups(ctx),
        };
        let page = adw::PreferencesPage::new();
        for group in &groups {
            page.add(group);
        }
        page
    }
}

/// Makes an empty group with a title.
pub(crate) fn group(title: &str) -> adw::PreferencesGroup {
    adw::PreferencesGroup::builder().title(title).build()
}
