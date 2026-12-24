//! Picks the output under the pointer for fullscreen.

use winit::event_loop::ActiveEventLoop;
use winit::monitor::MonitorHandle;
use winit::platform::wayland::ActiveEventLoopExtWayland;
use x11rb::connection::Connection as _;
use x11rb::protocol::xproto::ConnectionExt as _;

/// A rectangle as its origin and size in physical px.
type Rect = ((i32, i32), (u32, u32));

/// Returns `true` when `point` lies in the rectangle at `origin` of `size`.
pub(crate) fn contains(origin: (i32, i32), size: (u32, u32), point: (i32, i32)) -> bool {
    let (x, y) = (i64::from(point.0), i64::from(point.1));
    let (left, top) = (i64::from(origin.0), i64::from(origin.1));
    x >= left && y >= top && x < left + i64::from(size.0) && y < top + i64::from(size.1)
}

/// Returns the index of the first rectangle that holds `point`.
pub(crate) fn index_under(rects: &[Rect], point: (i32, i32)) -> Option<usize> {
    rects
        .iter()
        .position(|&(origin, size)| contains(origin, size, point))
}

/// Reads the pointer position on the X11 root window in physical px.
fn x11_pointer() -> Option<(i32, i32)> {
    let (connection, screen) = x11rb::connect(None).ok()?;
    let root = connection.setup().roots.get(screen)?.root;
    let reply = connection.query_pointer(root).ok()?.reply().ok()?;
    Some((i32::from(reply.root_x), i32::from(reply.root_y)))
}

/// Returns the output under the pointer.
///
/// Wayland gives clients no pointer position, so the compositor picks the output there. It
/// usually takes the output with the pointer or the focus.
pub(crate) fn under_pointer(event_loop: &ActiveEventLoop) -> Option<MonitorHandle> {
    if event_loop.is_wayland() {
        return None;
    }
    let point = x11_pointer()?;
    let monitors: Vec<MonitorHandle> = event_loop.available_monitors().collect();
    let rects: Vec<Rect> = monitors
        .iter()
        .map(|m| {
            let p = m.position();
            let s = m.size();
            ((p.x, p.y), (s.width, s.height))
        })
        .collect();
    index_under(&rects, point).and_then(|i| monitors.into_iter().nth(i))
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    const RECTS: [Rect; 2] = [((0, 0), (1920, 1080)), ((1920, 0), (2560, 1440))];

    #[rstest]
    #[case((10, 10), Some(0))]
    #[case((1919, 1079), Some(0))]
    #[case((1920, 0), Some(1))]
    #[case((3000, 1400), Some(1))]
    #[case((100, 1200), None)]
    #[case((-1, 5), None)]
    fn finds_the_rect_under_the_point(#[case] point: (i32, i32), #[case] expected: Option<usize>) {
        assert_eq!(index_under(&RECTS, point), expected);
    }
}
