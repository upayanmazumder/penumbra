use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::Path;

use anyhow::{Context, Result};
use image::{ImageFormat, ImageReader, imageops::FilterType};
use penumbra_core::{Palette, PlaybackStatus, Track};
use serde::Serialize;
use tempfile::NamedTempFile;

const COVER_MAX_EDGE: u32 = 512;

#[derive(Serialize)]
struct Snapshot<'a> {
    status: PlaybackStatus,
    track: Option<&'a Track>,
    palette: Palette,
    enabled: bool,
}

/// Publish a snapshot from a serial blocking worker. Each file is replaced atomically.
pub(crate) fn publish(
    runtime: &Path,
    status: PlaybackStatus,
    track: Option<&Track>,
    palette: Palette,
    enabled: bool,
    cover: Option<&Path>,
    refresh_cover: bool,
) -> Result<()> {
    fs::create_dir_all(runtime)
        .with_context(|| format!("create export directory {}", runtime.display()))?;
    let snapshot = serde_json::to_vec(&Snapshot {
        status,
        track,
        palette,
        enabled,
    })?;
    publish_colors(runtime, palette)?;
    let cover_result = if refresh_cover {
        publish_cover(runtime, cover)
    } else {
        Ok(())
    };
    // Publish metadata last so readers reacting to a new state see the new side files.
    write_if_changed(runtime, "state.json", &snapshot)?;
    cover_result
}

fn publish_colors(runtime: &Path, palette: Palette) -> Result<()> {
    let Palette {
        primary: a,
        secondary: b,
    } = palette;
    let css = format!("@define-color penumbra_a {a};\n@define-color penumbra_b {b};\n");
    let conf = format!(
        "$penumbra_a = rgb({:02x}{:02x}{:02x})\n$penumbra_b = rgb({:02x}{:02x}{:02x})\n",
        a.r, a.g, a.b, b.r, b.g, b.b,
    );
    write_if_changed(runtime, "colors.css", css.as_bytes())?;
    write_if_changed(runtime, "colors.conf", conf.as_bytes())
}

fn write_if_changed(runtime: &Path, name: &str, bytes: &[u8]) -> Result<()> {
    let path = runtime.join(name);
    match fs::read(&path) {
        Ok(previous) if previous == bytes => return Ok(()),
        Ok(_) => {}
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => {
            return Err(error).with_context(|| format!("read export {}", path.display()));
        }
    }

    replace(runtime, &path, |file| Ok(file.write_all(bytes)?))
}

fn publish_cover(runtime: &Path, cover: Option<&Path>) -> Result<()> {
    let path = runtime.join("cover.png");
    let Some(source) = cover else {
        return remove_cover(&path);
    };

    let result = (|| {
        // The media cache can give art a generic .img suffix.
        let mut art = ImageReader::open(source)
            .and_then(ImageReader::with_guessed_format)
            .with_context(|| format!("open cover art {}", source.display()))?
            .decode()
            .with_context(|| format!("decode cover art {}", source.display()))?;
        if art.width().max(art.height()) > COVER_MAX_EDGE {
            art = art.resize(COVER_MAX_EDGE, COVER_MAX_EDGE, FilterType::Triangle);
        }
        replace(runtime, &path, |file| {
            Ok(art.write_to(file, ImageFormat::Png)?)
        })
    })();

    if let Err(error) = result {
        // Art could not be exported for the new track. Do not advertise the previous cover.
        remove_cover(&path).with_context(|| format!("{error:#}"))?;
        return Err(error);
    }
    Ok(())
}

fn remove_cover(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).with_context(|| format!("remove cover {}", path.display())),
    }
}

fn replace(runtime: &Path, path: &Path, write: impl FnOnce(&mut File) -> Result<()>) -> Result<()> {
    let mut tmp = NamedTempFile::new_in(runtime)
        .with_context(|| format!("create temporary export for {}", path.display()))?;
    write(tmp.as_file_mut()).with_context(|| format!("write export {}", path.display()))?;
    tmp.persist(path)
        .with_context(|| format!("replace export {}", path.display()))?;
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage};
    use penumbra_core::PlayerId;
    use serde_json::json;
    use std::io::Read;
    use std::time::Duration;

    fn palette(a: &str, b: &str) -> Palette {
        Palette {
            primary: a.parse().unwrap(),
            secondary: b.parse().unwrap(),
        }
    }

    fn state(runtime: &Path) -> serde_json::Value {
        serde_json::from_reader(File::open(runtime.join("state.json")).unwrap()).unwrap()
    }

    fn fixture(path: &Path, width: u32, height: u32, pixel: [u8; 3]) {
        RgbImage::from_pixel(width, height, Rgb(pixel))
            .save_with_format(path, ImageFormat::Png)
            .unwrap();
    }

    #[test]
    fn publishes_consistent_state_and_colors_with_atomic_replacement() {
        let dir = tempfile::tempdir().unwrap();
        let runtime = dir.path().join("penumbra");
        let track = Track {
            title: "Fixture song".into(),
            artists: vec!["Fixture artist".into()],
            album: "Fixture album".into(),
            art_url: Some("file:///fixture.png".into()),
            length: Some(Duration::from_secs(90)),
            player: PlayerId("org.mpris.MediaPlayer2.fixture".into()),
        };
        let colors = palette("#112233", "#445566");
        publish(
            &runtime,
            PlaybackStatus::Playing,
            Some(&track),
            colors,
            true,
            None,
            true,
        )
        .unwrap();
        let expected_state = json!({
            "status": "Playing",
            "track": {
                "title": "Fixture song",
                "artists": ["Fixture artist"],
                "album": "Fixture album",
                "art_url": "file:///fixture.png",
                "length_us": 90_000_000,
                "player": "org.mpris.MediaPlayer2.fixture"
            },
            "palette": ["#112233", "#445566"],
            "enabled": true
        });
        assert_eq!(state(&runtime), expected_state);
        let css = "@define-color penumbra_a #112233;\n@define-color penumbra_b #445566;\n";
        let conf = "$penumbra_a = rgb(112233)\n$penumbra_b = rgb(445566)\n";
        assert_eq!(fs::read_to_string(runtime.join("colors.css")).unwrap(), css);
        assert_eq!(
            fs::read_to_string(runtime.join("colors.conf")).unwrap(),
            conf
        );

        let [old_state, mut old_css, mut old_conf] = ["state.json", "colors.css", "colors.conf"]
            .map(|name| File::open(runtime.join(name)).unwrap());
        publish(
            &runtime,
            PlaybackStatus::Stopped,
            None,
            palette("#aabbcc", "#ddeeff"),
            false,
            None,
            true,
        )
        .unwrap();
        assert_eq!(
            state(&runtime),
            json!({"status": "Stopped", "track": null, "palette": ["#aabbcc", "#ddeeff"], "enabled": false})
        );
        assert_eq!(
            fs::read_to_string(runtime.join("colors.css")).unwrap(),
            "@define-color penumbra_a #aabbcc;\n@define-color penumbra_b #ddeeff;\n"
        );
        assert_eq!(
            fs::read_to_string(runtime.join("colors.conf")).unwrap(),
            "$penumbra_a = rgb(aabbcc)\n$penumbra_b = rgb(ddeeff)\n"
        );
        assert_eq!(
            serde_json::from_reader::<_, serde_json::Value>(old_state).unwrap(),
            expected_state
        );
        let mut old = String::new();
        old_css.read_to_string(&mut old).unwrap();
        assert_eq!(old, css);
        old.clear();
        old_conf.read_to_string(&mut old).unwrap();
        assert_eq!(old, conf);
    }

    #[test]
    fn status_updates_do_not_replace_unchanged_colors() {
        use std::os::unix::fs::MetadataExt;

        let dir = tempfile::tempdir().unwrap();
        let runtime = dir.path();
        let colors = palette("#112233", "#445566");
        publish(
            runtime,
            PlaybackStatus::Playing,
            None,
            colors,
            true,
            None,
            true,
        )
        .unwrap();
        let paths = [runtime.join("colors.css"), runtime.join("colors.conf")];
        let old = paths.each_ref().map(|path| File::open(path).unwrap());
        publish(
            runtime,
            PlaybackStatus::Paused,
            None,
            colors,
            false,
            None,
            false,
        )
        .unwrap();
        assert_eq!(state(runtime)["status"], "Paused");
        assert_eq!(state(runtime)["enabled"], false);
        for (previous, path) in old.iter().zip(paths) {
            assert_eq!(
                previous.metadata().unwrap().ino(),
                fs::metadata(path).unwrap().ino()
            );
        }
    }

    #[test]
    fn refreshes_cover_with_a_size_cap_and_removes_it_when_absent() {
        let dir = tempfile::tempdir().unwrap();
        let runtime = dir.path().join("penumbra");
        let art = dir.path().join("art.img");
        let cover = runtime.join("cover.png");
        let colors = palette("#112233", "#445566");
        let publish_cover = |art, refresh| {
            publish(
                &runtime,
                PlaybackStatus::Playing,
                None,
                colors,
                true,
                art,
                refresh,
            )
            .unwrap();
        };
        fixture(&art, 640, 320, [255, 0, 0]);
        publish_cover(Some(&art), true);
        let out = image::open(&cover).unwrap().into_rgb8();
        assert_eq!(out.dimensions(), (512, 256));
        assert_eq!(out.get_pixel(0, 0), &Rgb([255, 0, 0]));
        let old = File::open(&cover).unwrap();

        fixture(&art, 4, 8, [0, 0, 255]);
        publish_cover(Some(&art), false);
        assert_eq!(image::image_dimensions(&cover).unwrap(), (512, 256));
        publish_cover(Some(&art), true);
        let out = image::open(&cover).unwrap().into_rgb8();
        assert_eq!(out.dimensions(), (4, 8));
        assert_eq!(out.get_pixel(0, 0), &Rgb([0, 0, 255]));
        let out = image::load(std::io::BufReader::new(old), ImageFormat::Png)
            .unwrap()
            .into_rgb8();
        assert_eq!(out.get_pixel(0, 0), &Rgb([255, 0, 0]));

        publish_cover(None, true);
        assert_eq!(
            fs::metadata(&cover).unwrap_err().kind(),
            ErrorKind::NotFound
        );
    }

    #[test]
    fn failed_cover_refresh_removes_stale_cover_and_still_publishes_state() {
        let dir = tempfile::tempdir().unwrap();
        let runtime = dir.path().join("penumbra");
        let art = dir.path().join("art.img");
        let colors = palette("#112233", "#445566");
        fixture(&art, 4, 4, [255, 0, 0]);
        publish(
            &runtime,
            PlaybackStatus::Playing,
            None,
            colors,
            true,
            Some(&art),
            true,
        )
        .unwrap();
        fs::write(&art, b"not an image").unwrap();
        let error = publish(
            &runtime,
            PlaybackStatus::Paused,
            None,
            colors,
            true,
            Some(&art),
            true,
        )
        .unwrap_err();
        assert!(format!("{error:#}").contains("decode cover art"));
        assert_eq!(state(&runtime)["status"], "Paused");
        assert_eq!(
            fs::metadata(runtime.join("cover.png")).unwrap_err().kind(),
            ErrorKind::NotFound
        );
    }
}
