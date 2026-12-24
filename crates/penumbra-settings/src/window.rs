//! The window layout: a sidebar, a content stack, a banner and toasts.

use relm4::adw::prelude::*;
use relm4::{Sender, adw, gtk};

use crate::app::AppMsg;
use crate::pages::Page;

/// The text of the banner when the daemon is absent.
pub(crate) const ABSENT_TEXT: &str = "penumbrad is not running";

/// The widgets that the app changes after startup.
pub(crate) struct Widgets {
    pub(crate) split: adw::NavigationSplitView,
    pub(crate) content: adw::NavigationPage,
    pub(crate) stack: gtk::Stack,
    pub(crate) banner: adw::Banner,
    pub(crate) toasts: adw::ToastOverlay,
}

impl Widgets {
    /// Builds the layout inside the window.
    pub(crate) fn build(window: &adw::ApplicationWindow, sender: &Sender<AppMsg>) -> Self {
        let stack = gtk::Stack::builder()
            .transition_type(gtk::StackTransitionType::Crossfade)
            .vexpand(true)
            .build();
        let banner = adw::Banner::builder()
            .title(ABSENT_TEXT)
            .button_label("Start")
            .build();
        let start = sender.clone();
        banner.connect_button_clicked(move |_| start.emit(AppMsg::StartDaemon));

        let content_view = adw::ToolbarView::new();
        content_view.add_top_bar(&adw::HeaderBar::new());
        content_view.add_top_bar(&banner);
        content_view.set_content(Some(&stack));
        let content = adw::NavigationPage::new(&content_view, Page::Light.title());

        let split = adw::NavigationSplitView::builder()
            .sidebar(&sidebar(sender))
            .content(&content)
            .min_sidebar_width(200.0)
            .build();
        let toasts = adw::ToastOverlay::new();
        toasts.set_child(Some(&split));
        window.set_content(Some(&toasts));
        window.add_breakpoint(collapse_breakpoint(&split));

        Self {
            split,
            content,
            stack,
            banner,
            toasts,
        }
    }

    /// Shows one page.
    pub(crate) fn select(&self, page: Page) {
        self.stack.set_visible_child_name(page.id());
        self.content.set_title(page.title());
        self.split.set_show_content(true);
    }

    /// Shows a message at the bottom of the window.
    pub(crate) fn toast(&self, text: &str) {
        let toast = adw::Toast::new(text);
        toast.set_timeout(5);
        self.toasts.add_toast(toast);
    }

    /// Shows or hides the absent banner and locks the pages while the daemon is absent.
    pub(crate) fn set_online(&self, online: bool) {
        self.banner.set_revealed(!online);
        self.stack.set_sensitive(online);
    }

    /// Replaces every page and keeps the visible one.
    pub(crate) fn replace_pages(&self, pages: Vec<(Page, adw::PreferencesPage)>) {
        let visible = self.stack.visible_child_name();
        while let Some(child) = self.stack.first_child() {
            self.stack.remove(&child);
        }
        for (page, widget) in pages {
            self.stack.add_named(&widget, Some(page.id()));
        }
        if let Some(name) = visible {
            self.stack.set_visible_child_name(&name);
        }
    }
}

fn sidebar(sender: &Sender<AppMsg>) -> adw::NavigationPage {
    let list = gtk::ListBox::builder()
        .css_classes(["navigation-sidebar"])
        .selection_mode(gtk::SelectionMode::Single)
        .build();
    for page in Page::ALL {
        let row = gtk::Box::builder()
            .spacing(12)
            .margin_top(6)
            .margin_bottom(6)
            .build();
        row.append(&gtk::Image::from_icon_name(page.icon()));
        row.append(&gtk::Label::new(Some(page.title())));
        list.append(&row);
    }
    if let Some(first) = list.row_at_index(0) {
        list.select_row(Some(&first));
    }
    let select = sender.clone();
    list.connect_row_activated(move |_, row| {
        let page = usize::try_from(row.index())
            .ok()
            .and_then(|i| Page::ALL.get(i));
        if let Some(&page) = page {
            select.emit(AppMsg::Select(page));
        }
    });
    let scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&list)
        .vexpand(true)
        .build();
    let view = adw::ToolbarView::new();
    view.add_top_bar(&adw::HeaderBar::new());
    view.set_content(Some(&scroll));
    adw::NavigationPage::new(&view, "penumbra")
}

fn collapse_breakpoint(split: &adw::NavigationSplitView) -> adw::Breakpoint {
    let condition = adw::BreakpointCondition::new_length(
        adw::BreakpointConditionLengthType::MaxWidth,
        600.0,
        adw::LengthUnit::Sp,
    );
    let breakpoint = adw::Breakpoint::new(condition);
    breakpoint.add_setter(split, "collapsed", Some(&true.to_value()));
    breakpoint
}
