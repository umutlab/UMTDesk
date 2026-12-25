//! Which edges on the screen catch snow: the tops of windows and the box being typed in.

use crate::geometry::Rect;

/// More would cost time and be hardly noticed.
const MAX_LEDGES: usize = 12;

/// A window that hides what is behind it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seen {
    pub id: isize,
    pub rect: Rect,
    /// An ordinary window with a frame, not a menu or a popup, and not maximised.
    pub framed: bool,
    pub zoomed: bool,
}

/// The box that has the keyboard, in the window `window`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Field {
    pub window: isize,
    pub rect: Rect,
}

/// The top of something, in the coordinates of one monitor's snow.
#[derive(Clone, Debug, PartialEq)]
pub struct Edge {
    pub id: isize,
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub field: bool,
    /// The parts that no other window covers.
    pub open: Vec<(f32, f32)>,
}

/// The edges on the monitor `area`. `seen` goes from front to back.
pub fn edges(seen: &[Seen], field: Option<Field>, area: Rect, floor: i32, scale: f32) -> Vec<Edge> {
    let px = |v: f32| (v * scale) as i32;
    let mut out = Vec::new();
    let mut add = |id, r: Rect, in_front: &[Seen], field| {
        // There must be room for the snow above, and something to see below.
        if out.len() >= MAX_LEDGES || r.top < area.top + px(14.0) || r.top > floor - px(24.0) {
            return;
        }
        let row = r.top - px(4.0);
        let mut open = vec![(r.left.max(area.left), r.right.min(area.right))];
        for c in in_front.iter().map(|s| s.rect).filter(|c| c.top <= row && c.bottom > row) {
            open = open.into_iter().flat_map(|(a, b)| [(a, b.min(c.left)), (a.max(c.right), b)]).collect();
            open.retain(|(a, b)| a < b);
        }
        open.retain(|(a, b)| b - a >= px(12.0));
        // Windows that are only covered keep their snow; a covered box is not in use.
        let elsewhere = r.left >= area.right || r.right <= area.left;
        if open.is_empty() && (field || elsewhere) {
            return;
        }
        let x = |v: i32| (v - area.left) as f32 / scale;
        out.push(Edge {
            id,
            left: x(r.left),
            right: x(r.right),
            top: (r.top - area.top) as f32 / scale,
            field,
            open: open.into_iter().map(|(a, b)| (x(a), x(b))).collect(),
        });
    };
    if let Some(f) = field
        && let Some(i) = seen.iter().position(|s| s.id == f.window)
    {
        // Another id than its window, which may be a ledge itself.
        add(!f.window, f.rect, &seen[..i], true);
    }
    for (i, s) in seen.iter().enumerate() {
        if s.framed && s.rect.width() >= px(90.0) && s.rect.height() >= px(60.0) {
            add(s.id, s.rect, &seen[..i], false);
        }
    }
    out
}

/// Chooses what looks like the box around a text field from the field and its parents.
/// `web` is the scale of the screen if a browser draws it.
pub fn around_field(chain: &[Rect], web: Option<f32>) -> Option<Rect> {
    let mut best = *chain.first()?;
    if !(60..=6000).contains(&best.width()) || !(12..=400).contains(&best.height()) {
        return None;
    }
    let text = best;
    for (i, r) in chain.iter().enumerate().skip(1) {
        // A box is a little bigger all around. Anything else is a page or a pane.
        let near = (0..=24).contains(&(text.top - r.top)) && (0..=80).contains(&(r.bottom - text.bottom));
        let wide = (0..=160).contains(&(text.left - r.left)) && (0..=240).contains(&(r.right - text.right));
        // As wide as what it is in: a bar across a pane.
        let bar = chain.get(i + 1).is_some_and(|p| p.width() <= r.width() + 4);
        if !(near && wide) || bar {
            break;
        }
        best = *r;
    }
    if let Some(scale) = web
        && best == text
        && (text.height() as f32) < 27.0 * scale
    {
        // One bare line of text. The box around it has about this much padding.
        let (x, y) = ((13.0 * scale) as i32, (9.0 * scale) as i32);
        best = Rect::new(text.left - x, text.top - y, text.right + x, text.bottom + y);
    }
    Some(best)
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect::new(1000, 0, 2920, 1080);

    fn window(id: isize, rect: Rect) -> Seen {
        Seen { id, rect, framed: true, zoomed: false }
    }

    fn found(seen: &[Seen], field: Option<Field>) -> Vec<Edge> {
        edges(seen, field, AREA, 1032, 1.0)
    }

    #[test]
    fn the_top_of_a_window_is_a_ledge_in_local_coordinates() {
        let e = edges(&[window(5, Rect::new(1200, 300, 1800, 700))], None, AREA, 1032, 2.0);
        let expected =
            Edge { id: 5, left: 100.0, right: 400.0, top: 150.0, field: false, open: vec![(100.0, 400.0)] };
        assert_eq!(e, [expected]);
    }

    #[test]
    fn windows_in_front_cover_a_part_of_it() {
        let front = window(1, Rect::new(1400, 200, 1500, 900));
        let behind = window(2, Rect::new(1200, 300, 1800, 700));
        let e = found(&[front, behind], None);
        assert_eq!(e.len(), 2);
        assert_eq!(e[1].open, [(200.0, 400.0), (500.0, 800.0)]);
        // The other way round nothing is covered.
        assert_eq!(found(&[behind, front], None)[0].open, [(200.0, 800.0)]);
        // A window in front that lies lower does not touch the edge.
        let low = window(1, Rect::new(1400, 320, 1500, 900));
        assert_eq!(found(&[low, behind], None)[1].open, [(200.0, 800.0)]);
    }

    #[test]
    fn menus_maximised_tiny_and_far_away_windows_catch_nothing() {
        let good = Rect::new(1200, 300, 1800, 700);
        let menu = Seen { framed: false, ..window(1, good) };
        let at_the_top = window(2, Rect::new(1200, 0, 1800, 700));
        let tiny = window(3, Rect::new(1200, 300, 1240, 700));
        let elsewhere = window(4, Rect::new(100, 300, 900, 700));
        let below = window(5, Rect::new(1200, 1030, 1800, 1300));
        for w in [menu, at_the_top, tiny, elsewhere, below] {
            assert_eq!(found(&[w], None), [], "{w:?}");
        }
    }

    #[test]
    fn a_window_on_two_monitors_is_open_only_on_this_one() {
        let e = found(&[window(1, Rect::new(700, 300, 1300, 700))], None);
        assert_eq!((e[0].left, e[0].open.as_slice()), (-300.0, &[(0.0, 300.0)][..]));
    }

    #[test]
    fn the_box_being_typed_in_is_a_ledge_even_in_a_maximised_window() {
        let chat = Seen { framed: false, ..window(7, Rect::new(1000, 0, 2920, 1032)) };
        let field = Some(Field { window: 7, rect: Rect::new(1500, 960, 2800, 1010) });
        let e = found(&[chat], field);
        assert_eq!(e.len(), 1);
        assert!(e[0].field && e[0].id != 7 && e[0].top == 960.0);
        assert_eq!(e[0].open, [(500.0, 1800.0)]);
        // Covered by another program, or in a window that is gone.
        assert!(found(&[window(1, Rect::new(1100, 100, 2900, 1032)), chat], field).iter().all(|e| !e.field));
        assert_eq!(found(&[], field), []);
    }

    #[test]
    fn there_are_never_too_many() {
        let many: Vec<Seen> =
            (0..50).map(|i| window(i, Rect::new(1100, 1000 - i as i32 * 15, 1900, 1020))).collect();
        assert_eq!(found(&many, None).len(), MAX_LEDGES);
    }

    #[test]
    fn a_text_field_grows_to_the_box_drawn_around_it() {
        let text = Rect::new(600, 962, 1700, 992);
        let pill = Rect::new(560, 950, 1760, 1004);
        let page = Rect::new(400, 0, 1900, 1032);
        assert_eq!(around_field(&[text, pill, page], None), Some(pill));
        assert_eq!(around_field(&[text, page], None), Some(text));
        assert_eq!(around_field(&[page], None), None, "a whole document is not a box");
        assert_eq!(around_field(&[Rect::new(0, 0, 20, 20)], None), None);
        assert_eq!(around_field(&[], None), None);
    }

    #[test]
    fn a_web_page_tells_only_the_line_of_text_inside_its_box() {
        // As Chrome reports a chat: the line, the bar at the bottom, the page.
        let line = Rect::new(738, 882, 1562, 902);
        let bar = Rect::new(708, 862, 1592, 922);
        let page = Rect::new(708, 361, 1592, 922);
        let found = around_field(&[line, bar, page], Some(1.0)).unwrap();
        assert!((868..=876).contains(&found.top) && (722..=730).contains(&found.left), "{found:?}");
        let tall = Rect::new(738, 862, 1562, 902);
        assert_eq!(around_field(&[tall, page], Some(1.0)), Some(tall), "an input has its padding inside");
    }
}
