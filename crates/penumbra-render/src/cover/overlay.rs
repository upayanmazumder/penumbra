//! Layout of the text over the cover: the `poster` title, the caption and the idle message.

use super::text::{TextBlock, TitleBox};

const WHITE: [u8; 3] = [255, 255, 255];
const GREY: [u8; 3] = [200, 200, 200];

/// The share of the short side that the caption keeps from the target edges.
const CAPTION_MARGIN: f32 = 0.04;

/// The `poster` title over the bottom of the art box.
pub(crate) fn poster_title(text: &str, box_origin: [f32; 2], box_size: [f32; 2]) -> TextBlock<'_> {
    let margin = box_size[0] * 0.06;
    let area = TitleBox {
        left: box_origin[0] + margin,
        top: box_origin[1] + box_size[1] * 0.62,
        width: box_size[0] - 2.0 * margin,
        height: box_size[1] * 0.38 - margin,
    };
    TextBlock {
        text,
        area,
        size: (area.height / 3.0).max(8.0),
        bold: true,
        wrap: true,
        centered: false,
        color: WHITE,
    }
}

/// The title and the artist at the bottom left of the target. Each takes one line.
pub(crate) fn caption<'a>(
    target: (u32, u32),
    title: &'a str,
    artist: &'a str,
) -> [TextBlock<'a>; 2] {
    let (w, h) = (target.0 as f32, target.1 as f32);
    let short = w.min(h);
    let margin = CAPTION_MARGIN * short;
    let width = ((w - 2.0 * margin) * 0.45).max(1.0);
    let title_size = (0.045 * short).max(10.0);
    let artist_size = (0.03 * short).max(8.0);
    let artist_line = artist_size * 1.25;
    let title_line = title_size * 1.25;
    let artist_top = h - margin - artist_line;
    let title_top = if artist.trim().is_empty() {
        h - margin - title_line
    } else {
        artist_top - title_line
    };
    let block = |text, top, size, line, bold, color| TextBlock {
        text,
        area: TitleBox {
            left: margin,
            top,
            width,
            height: line,
        },
        size,
        bold,
        wrap: false,
        centered: false,
        color,
    };
    [
        block(title, title_top, title_size, title_line, true, WHITE),
        block(artist, artist_top, artist_size, artist_line, false, GREY),
    ]
}

/// The idle message in the middle of the target.
pub(crate) fn idle_message(target: (u32, u32), text: &str) -> TextBlock<'_> {
    let (w, h) = (target.0 as f32, target.1 as f32);
    let size = (0.07 * w.min(h)).max(12.0);
    let line = size * 1.25;
    TextBlock {
        text,
        area: TitleBox {
            left: 0.0,
            top: (h - line) * 0.5,
            width: w,
            height: line,
        },
        size,
        bold: true,
        wrap: false,
        centered: true,
        color: WHITE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caption_sits_at_the_bottom_left() {
        let [title, artist] = caption((1280, 720), "Song", "Artist");
        let margin = 0.04 * 720.0;
        assert_eq!(title.area.left, margin);
        assert_eq!(artist.area.left, margin);
        assert!(title.area.top + title.area.height <= artist.area.top + 0.01);
        let bottom = artist.area.top + artist.area.height;
        assert!((bottom - (720.0 - margin)).abs() < 0.01, "{bottom}");
        assert!(title.area.width < 640.0);
    }

    #[test]
    fn title_drops_to_the_bottom_without_artist() {
        let [title, _] = caption((1280, 720), "Song", "");
        let bottom = title.area.top + title.area.height;
        assert!((bottom - (720.0 - 0.04 * 720.0)).abs() < 0.01, "{bottom}");
    }

    #[test]
    fn idle_message_is_centered() {
        let block = idle_message((800, 600), "Nothing playing");
        assert!(block.centered);
        assert_eq!(block.area.width, 800.0);
        let middle = block.area.top + block.area.height * 0.5;
        assert!((middle - 300.0).abs() < 0.01);
    }
}
