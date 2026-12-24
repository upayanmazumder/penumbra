//! Small builders for preference rows.

use std::rc::Rc;

use penumbra_core::Rgb;
use relm4::adw::prelude::*;
use relm4::{adw, gtk};

use crate::change::Choices;

/// Builds a switch row.
pub(crate) fn switch_row(
    title: &str,
    subtitle: &str,
    active: bool,
    on_change: impl Fn(bool) + 'static,
) -> adw::SwitchRow {
    let row = adw::SwitchRow::builder()
        .title(title)
        .subtitle(subtitle)
        .active(active)
        .build();
    row.connect_active_notify(move |row| on_change(row.is_active()));
    row
}

/// Builds a dropdown row from fixed choices.
pub(crate) fn choice_row<T: PartialEq + Copy + 'static>(
    title: &str,
    choices: &'static Choices<T>,
    selected: T,
    on_change: impl Fn(T) + 'static,
) -> adw::ComboRow {
    let row = string_row(title, choices.labels, choices.position(selected));
    row.connect_selected_notify(move |row| {
        if let Some(value) = choices.get(row.selected()) {
            on_change(value);
        }
    });
    row
}

/// Builds a dropdown row from a list of strings.
pub(crate) fn string_row(title: &str, items: &[&str], selected: u32) -> adw::ComboRow {
    let model = gtk::StringList::new(items);
    adw::ComboRow::builder()
        .title(title)
        .model(&model)
        .selected(selected)
        .build()
}

/// The range and format of a slider.
pub(crate) struct Range {
    pub(crate) min: f64,
    pub(crate) max: f64,
    pub(crate) step: f64,
    pub(crate) digits: i32,
}

/// Builds a row with a slider.
pub(crate) fn scale_row(
    title: &str,
    range: &Range,
    value: f64,
    on_change: impl Fn(f64) + 'static,
) -> adw::ActionRow {
    let scale = gtk::Scale::with_range(
        gtk::Orientation::Horizontal,
        range.min,
        range.max,
        range.step,
    );
    scale.set_value(value);
    scale.set_digits(range.digits);
    scale.set_draw_value(true);
    scale.set_value_pos(gtk::PositionType::Left);
    scale.set_hexpand(true);
    scale.set_width_request(220);
    scale.set_valign(gtk::Align::Center);
    scale.connect_value_changed(move |scale| on_change(scale.value()));
    let row = adw::ActionRow::builder().title(title).build();
    row.add_suffix(&scale);
    row
}

/// Builds a row with a color button.
pub(crate) fn color_row(
    title: &str,
    color: Rgb,
    on_change: impl Fn(Rgb) + 'static,
) -> adw::ActionRow {
    let dialog = gtk::ColorDialog::builder().with_alpha(false).build();
    let button = gtk::ColorDialogButton::new(Some(dialog));
    button.set_rgba(&to_rgba(color));
    button.set_valign(gtk::Align::Center);
    button.connect_rgba_notify(move |button| {
        let rgba = button.rgba();
        on_change(rgb_from_channels(rgba.red(), rgba.green(), rgba.blue()));
    });
    let row = adw::ActionRow::builder().title(title).build();
    row.add_suffix(&button);
    row.set_activatable_widget(Some(&button));
    row
}

fn to_rgba(color: Rgb) -> gtk::gdk::RGBA {
    let channel = |c: u8| f32::from(c) / 255.0;
    gtk::gdk::RGBA::new(channel(color.r), channel(color.g), channel(color.b), 1.0)
}

/// Converts float channels in `0.0..=1.0` to an 8-bit color.
pub(crate) fn rgb_from_channels(r: f32, g: f32, b: f32) -> Rgb {
    let byte = |c: f32| (c.clamp(0.0, 1.0) * 255.0).round() as u8;
    Rgb::new(byte(r), byte(g), byte(b))
}

/// Builds a group that edits a list of strings with add and remove rows.
pub(crate) fn list_group(
    title: &str,
    description: &str,
    items: &[String],
    on_remove: impl Fn(usize) + 'static,
    on_add: impl Fn(String) + 'static,
) -> adw::PreferencesGroup {
    let on_remove = Rc::new(on_remove);
    let group = adw::PreferencesGroup::builder()
        .title(title)
        .description(description)
        .build();
    for (index, item) in items.iter().enumerate() {
        let row = adw::ActionRow::builder().title(item.as_str()).build();
        let button = gtk::Button::builder()
            .icon_name("list-remove-symbolic")
            .tooltip_text("Remove")
            .valign(gtk::Align::Center)
            .css_classes(["flat"])
            .build();
        let remove = Rc::clone(&on_remove);
        button.connect_clicked(move |_| remove(index));
        row.add_suffix(&button);
        group.add(&row);
    }
    let entry = adw::EntryRow::builder()
        .title("Add")
        .show_apply_button(true)
        .build();
    entry.connect_apply(move |entry| {
        let text = entry.text().trim().to_owned();
        if !text.is_empty() {
            on_add(text);
        }
    });
    group.add(&entry);
    group
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    #[rstest]
    #[case(0.0, 0.5, 1.0, Rgb::new(0, 128, 255))]
    #[case(-1.0, 2.0, 0.2, Rgb::new(0, 255, 51))]
    fn converts_channels(#[case] r: f32, #[case] g: f32, #[case] b: f32, #[case] rgb: Rgb) {
        assert_eq!(rgb_from_channels(r, g, b), rgb);
    }
}
