//! Replaces the secondary color with the complement of the primary color.

wit_bindgen::generate!({
    world: "plugin",
    path: "../../../../wit/plugin.wit",
});

use penumbra::plugin::types::Rgb;

struct Complement;

impl Guest for Complement {
    fn on_track(_t: Option<Track>) {}

    fn on_playback(_s: Playback) {}

    fn on_palette(p: Palette) -> Option<Palette> {
        let c = p.primary;
        let secondary = Rgb {
            r: 255 - c.r,
            g: 255 - c.g,
            b: 255 - c.b,
        };
        Some(Palette {
            primary: p.primary,
            secondary,
        })
    }

    fn on_beat(_strength: f32) {}
}

export!(Complement);
