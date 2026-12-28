//! Window-relative rectangles for the panel's parts, in logical (CSS) pixels like chrome.html;
//! `Rect::scaled` turns them into screen pixels.
use crate::session::{Edge, MonitorId};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    /// Half-open: left/top edges are inside, right/bottom are not.
    pub fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.x as f64 && x < (self.x + self.w) as f64 && y >= self.y as f64 && y < (self.y + self.h) as f64
    }

    pub fn overlaps(&self, o: &Rect) -> bool {
        self.x < o.x + o.w && o.x < self.x + self.w && self.y < o.y + o.h && o.y < self.y + self.h
    }

    /// Logical pixels to screen pixels at display scale `k`. The edges are rounded, so neighbours still meet.
    pub fn scaled(&self, k: f64) -> Rect {
        let px = |v: i32| (v as f64 * k).round() as i32;
        let (x, y) = (px(self.x), px(self.y));
        Rect { x, y, w: px(self.x + self.w) - x, h: px(self.y + self.h) - y }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Monitor {
    pub at: MonitorId,
    pub rect: Rect,
    /// Screen units per logical pixel.
    pub scale: f64,
    /// The system's main screen.
    pub main: bool,
}

/// The monitor with this name; of several (two of the same model on a Mac), the one nearest to where it was.
pub fn find_monitor<'a>(monitors: &'a [Monitor], id: &MonitorId) -> Option<&'a Monitor> {
    let far = |m: &Monitor| (m.at.x as i64 - id.x as i64).abs() + (m.at.y as i64 - id.y as i64).abs();
    monitors.iter().filter(|m| m.at.name == id.name).min_by_key(|m| far(m))
}

/// The panel's monitor: the one the user chose if it's connected, else the one it's on, else the one
/// under the panel's centre, else the main one, else any.
pub fn pick_monitor<'a>(monitors: &'a [Monitor], chosen: Option<&MonitorId>, current: &MonitorId, panel: Rect) -> Option<&'a Monitor> {
    let (cx, cy) = ((panel.x + panel.w / 2) as f64, (panel.y + panel.h / 2) as f64);
    chosen
        .and_then(|id| find_monitor(monitors, id))
        .or_else(|| find_monitor(monitors, current))
        .or_else(|| monitors.iter().find(|m| m.rect.contains(cx, cy)))
        .or_else(|| monitors.iter().find(|m| m.main))
        .or_else(|| monitors.first())
}

pub const STRIP_W: i32 = 56;
pub const TABBAR_H: i32 = 44; // room above the tabs for their unread badges
/// Room for the bottom tab pill: a 45px pill (36px at 1.25x) with about 10px clear above and below.
pub const PILL_H: i32 = 76;
/// Width of the tab column when tabs are vertical, and when it's collapsed to icons.
pub const TABCOL_W: i32 = 180;
pub const TABCOL_ICONS_W: i32 = 44;

/// The vertical tab column's width for these settings (0 = tabs across the top).
pub fn tab_column(s: &crate::session::Settings) -> i32 {
    match (s.vertical_tabs, s.tabs_collapsed) {
        (false, _) => 0,
        (true, false) => TABCOL_W,
        (true, true) => TABCOL_ICONS_W,
    }
}
/// Chrome margin around the page view where the window can be dragged to resize.
pub const GRIP: i32 = 5;

pub struct Layout {
    pub strip: Rect,
    pub tabbar: Rect,
    pub content: Rect,
}

/// Pad strip on the side facing the screen edge, with a GRIP margin on the content's outer side
/// for resizing. The bar is on top with the content below it, except with `pill` (Comms with tabs
/// across, Edgar's pick 2026-12-22): then it floats as a pill at the bottom, content above it.
/// Vertical tabs take a `tab_col` wide column beside the strip.
pub fn layout(edge: Edge, w: i32, h: i32, tab_col: i32, pill: bool) -> Layout {
    let rest_w = (w - STRIP_W).max(0);
    let col = tab_col.min(rest_w);
    let (strip_x, rest_x, content_x) = if edge.strip_left() { (0, STRIP_W, STRIP_W + col) } else { (rest_w, 0, GRIP) };
    let pill = pill && col == 0;
    let bar_h = if pill { PILL_H } else { TABBAR_H };
    let (bar_y, content_y) = if pill { ((h - bar_h).max(0), GRIP) } else { (0, TABBAR_H) };
    Layout {
        strip: Rect { x: strip_x, y: 0, w: STRIP_W, h },
        tabbar: Rect { x: rest_x, y: bar_y, w: rest_w, h: bar_h },
        content: Rect { x: content_x, y: content_y, w: (rest_w - col - GRIP).max(0), h: (h - bar_h - GRIP).max(0) },
    }
}

/// One dock: a slim bar on top (page name, back, shields) and the dock along the bottom.
pub const DOCK_TOP_H: i32 = 36;
/// A 60px dock 10px off the bottom, with room above it for the icons to grow.
pub const DOCK_H: i32 = 80;

/// The page area with the dock on: the full width between the two bars.
pub fn dock_content(w: i32, h: i32) -> Rect {
    Rect { x: GRIP, y: DOCK_TOP_H, w: (w - GRIP * 2).max(0), h: (h - DOCK_TOP_H - DOCK_H).max(0) }
}

/// Space between split-view panes.
pub const SPLIT_GAP: i32 = 8; // wide enough to grab and drag

/// `n` equal panes filling `content`, side by side or stacked (`rows`).
/// `gap`: SPLIT_GAP in the units of `content`. `sizes`: each pane's share (summing to 1), as the user dragged them; equal shares when it doesn't fit `n`.
pub fn split_rects(content: Rect, n: usize, rows: bool, sizes: &[f64], gap: i32) -> Vec<Rect> {
    let n = n.max(1) as i32;
    let total = if rows { content.h } else { content.w };
    let room = (total - gap * (n - 1)).max(0);
    let share = |i: i32| if sizes.len() == n as usize { sizes[i as usize] } else { 1.0 / n as f64 };
    let mut off = 0;
    (0..n)
        .map(|i| {
            let start = off;
            // The last pane takes the rounding leftover, so the panes always reach the edge.
            let len = if i == n - 1 { (total - start).max(0) } else { (room as f64 * share(i)).floor() as i32 };
            off = start + len + gap;
            let off = start;
            if rows {
                Rect { x: content.x, y: content.y + off, w: content.w, h: len }
            } else {
                Rect { x: content.x + off, y: content.y, w: len, h: content.h }
            }
        })
        .collect()
}

#[cfg(test)]
mod split_tests {
    use super::*;

    #[test]
    fn panes_fill_the_content_with_gaps() {
        let c = Rect { x: 5, y: 36, w: 400, h: 600 };
        assert_eq!(split_rects(c, 1, false, &[], SPLIT_GAP), vec![c]);
        let cols = split_rects(c, 3, false, &[], SPLIT_GAP);
        assert_eq!(cols.len(), 3);
        assert_eq!(cols[0], Rect { x: 5, y: 36, w: 128, h: 600 });
        assert_eq!(cols[1].x, 5 + 128 + SPLIT_GAP);
        assert_eq!(cols[2].x + cols[2].w, c.x + c.w);
        let rows = split_rects(c, 2, true, &[0.25, 0.75], SPLIT_GAP);
        assert_eq!(rows[0].h, 148);
        assert_eq!(rows[1].y, 36 + 148 + SPLIT_GAP);
        assert_eq!(rows[1].y + rows[1].h, c.y + c.h);
        let rows = split_rects(c, 2, true, &[], SPLIT_GAP);
        assert_eq!(rows[0], Rect { x: 5, y: 36, w: 400, h: 296 });
        assert_eq!(rows[1].y + rows[1].h, c.y + c.h);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_contains_is_half_open() {
        let r = Rect { x: 10, y: 10, w: 10, h: 10 };
        assert!(r.contains(10.0, 10.0));
        assert!(r.contains(19.9, 19.9));
        assert!(!r.contains(20.0, 15.0));
        assert!(!r.contains(9.9, 15.0));
    }

    const A: Rect = Rect { x: 0, y: 0, w: 1920, h: 1080 };
    const B: Rect = Rect { x: 1920, y: 0, w: 2560, h: 1440 };

    fn mon(name: &str, rect: Rect, main: bool) -> Monitor {
        Monitor { at: MonitorId { name: name.into(), x: rect.x, y: rect.y }, rect, scale: 1.0, main }
    }
    const PANEL: Rect = Rect { x: 4000, y: 0, w: 480, h: 1440 };

    #[test]
    fn pick_monitor_keeps_the_panels_monitor() {
        let all = [mon("a", A, true), mon("b", B, false)];
        assert_eq!(pick_monitor(&all, None, &all[1].at, PANEL), Some(&all[1]));
        // The main screen's resolution changed, which moved the second one.
        let moved = [mon("a", Rect { w: 2560, ..A }, true), mon("b", Rect { x: 2560, ..B }, false)];
        assert_eq!(pick_monitor(&moved, None, &all[1].at, PANEL), Some(&moved[1]));
    }

    #[test]
    fn pick_monitor_takes_the_chosen_one_while_connected() {
        let all = [mon("a", A, true), mon("b", B, false)];
        let chosen = Some(&all[1].at);
        assert_eq!(pick_monitor(&all, chosen, &all[0].at, PANEL), Some(&all[1]));
        assert_eq!(pick_monitor(&all[..1], chosen, &all[1].at, PANEL), Some(&all[0]), "unplugged: the main one");
        assert_eq!(pick_monitor(&all, chosen, &all[0].at, PANEL), Some(&all[1]), "back once plugged in again");
        assert_eq!(pick_monitor(&[], chosen, &all[0].at, PANEL), None);
    }

    #[test]
    fn two_monitors_of_one_model_are_told_apart_by_place() {
        let all = [mon("same", A, true), mon("same", B, false)];
        assert_eq!(find_monitor(&all, &all[1].at), Some(&all[1]));
        assert_eq!(find_monitor(&all, &MonitorId { x: 2560, ..all[1].at.clone() }), Some(&all[1]));
    }

    #[test]
    fn layout_puts_strip_on_edge_side() {
        let l = layout(Edge::Right, 480, 1000, 0, true);
        assert_eq!(l.strip, Rect { x: 424, y: 0, w: 56, h: 1000 });
        assert_eq!(l.tabbar, Rect { x: 0, y: 924, w: 424, h: 76 }, "tabs: a pill at the bottom");
        assert_eq!(l.content, Rect { x: 5, y: 5, w: 419, h: 919 });
        let l = layout(Edge::BottomLeft, 480, 1000, 0, true);
        assert_eq!(l.strip.x, 0);
        assert_eq!(l.tabbar, Rect { x: 56, y: 924, w: 424, h: 76 });
        assert_eq!(l.content, Rect { x: 56, y: 5, w: 419, h: 919 });
        let l = layout(Edge::Right, 480, 1000, 0, false);
        assert_eq!((l.tabbar.y, l.content.y), (0, 44), "other pads: the bar on top");
        assert_eq!(layout(Edge::Right, 480, 1000, TABCOL_W, true).content.y, 44, "vertical tabs keep the top bar");
    }

    #[test]
    fn dock_gives_the_page_the_full_width() {
        assert_eq!(dock_content(480, 720), Rect { x: 5, y: 36, w: 470, h: 604 });
        assert_eq!(dock_content(4, 50), Rect { x: 5, y: 36, w: 0, h: 0 });
    }

    #[test]
    fn scaled_page_area_clears_the_bars() {
        // Edgar's Windows PC at 150%: the page covered 40 px of the 120 px dock.
        for k in [1.0, 1.25, 1.5, 1.75, 2.0, 2.25, 3.0] {
            let (w, h) = ((480.0 * k) as i32, (720.0 * k) as i32);
            let c = dock_content((w as f64 / k) as i32, (h as f64 / k) as i32).scaled(k);
            assert!(c.y as f64 >= DOCK_TOP_H as f64 * k - 0.5, "{k}: top bar covered");
            let dock = h as f64 - (c.y + c.h) as f64;
            assert!((dock - DOCK_H as f64 * k).abs() <= k + 0.5, "{k}: {dock}");
        }
    }

    #[test]
    fn overlaps_needs_shared_area() {
        assert!(!A.overlaps(&B), "side by side only touch");
        assert!(B.overlaps(&Rect { x: 1919, y: 0, w: 2, h: 10 }));
    }

    #[test]
    fn vertical_tabs_take_a_column_beside_the_strip() {
        assert_eq!(layout(Edge::Right, 480, 1000, TABCOL_W, false).content, Rect { x: 5, y: 44, w: 239, h: 951 });
        assert_eq!(layout(Edge::Left, 480, 1000, TABCOL_W, false).content, Rect { x: 236, y: 44, w: 239, h: 951 });
        let mut s = crate::session::Settings::default();
        assert_eq!(tab_column(&s), 0);
        s.vertical_tabs = true;
        assert_eq!(tab_column(&s), TABCOL_W);
        s.tabs_collapsed = true;
        assert_eq!(tab_column(&s), TABCOL_ICONS_W);
        assert_eq!(layout(Edge::Left, 480, 1000, TABCOL_ICONS_W, false).content.x, 100);
    }
}
