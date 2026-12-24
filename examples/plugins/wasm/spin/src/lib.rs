//! A test guest whose `on-palette` never returns. The host must stop it.

wit_bindgen::generate!({
    world: "plugin",
    path: "../../../../wit/plugin.wit",
});

struct Spin;

impl Guest for Spin {
    fn on_track(_t: Option<Track>) {}

    fn on_playback(_s: Playback) {}

    fn on_palette(_p: Palette) -> Option<Palette> {
        let mut n: u64 = 0;
        loop {
            n = std::hint::black_box(n.wrapping_add(1));
        }
    }

    fn on_beat(_strength: f32) {}
}

export!(Spin);
