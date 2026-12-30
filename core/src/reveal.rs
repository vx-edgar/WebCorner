//! When the panel slides in and out. Pure: the app feeds it pointer and focus each tick.
pub use crate::layout::Rect;
use crate::session::{Edge, Settings};

pub const EDGE_PX: f64 = 2.0;
/// Corner hot spots: a square this big at the corner.
pub const CORNER_PX: f64 = 6.0;
pub const DWELL_MS: u64 = 100;
pub const LEAVE_GRACE_MS: u64 = 400;
pub const SLIDE_MS: u64 = 260;
/// A detached panel fades instead of sliding.
pub const FADE_MS: u64 = 140;
/// A detached panel can be far from the hot spot: how long the pointer has to get there.
pub const REACH_MS: u64 = 3000;
pub const LEAVE_MARGIN_PX: f64 = 8.0;

pub struct Inputs {
    pub now_ms: u64,
    pub pointer: (f64, f64),
    pub monitor: Rect,
    /// The panel's on-screen rect when fully shown.
    pub panel: Rect,
    pub editing: bool,
    /// The Stay button.
    pub pinned: bool,
    pub app_focused: bool,
    /// The panel sits where the user put it, not at the hot spot.
    pub detached: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Hidden,
    Showing { since_ms: u64 },
    Shown,
    Hiding { since_ms: u64 },
}

pub struct Reveal {
    pub phase: Phase,
    edge_since: Option<u64>,
    away_since: Option<u64>,
    /// Set by Tuck: no reveal until the pointer has been away from the edge once.
    tucked: bool,
    focus_pending: bool,
    /// Shown, and the pointer has left the hot spot since: a fresh touch can toggle a pinned panel.
    left_spot: bool,
    /// The pointer has been on the panel since it began to show.
    reached: bool,
    /// How long showing and hiding take.
    anim_ms: u64,
}

impl Default for Reveal {
    fn default() -> Self {
        Self::new()
    }
}

fn in_edge_zone(edge: Edge, m: Rect, (x, y): (f64, f64)) -> bool {
    if !m.contains(x, y) {
        return false;
    }
    let near_l = x < m.x as f64 + EDGE_PX;
    let near_r = x >= (m.x + m.w) as f64 - EDGE_PX;
    let near_t = y < m.y as f64 + EDGE_PX;
    let near_b = y >= (m.y + m.h) as f64 - EDGE_PX;
    let corner = |cx: f64, cy: f64| (x - cx).abs() < CORNER_PX && (y - cy).abs() < CORNER_PX;
    let (l, t, r, b) = (m.x as f64, m.y as f64, (m.x + m.w) as f64, (m.y + m.h) as f64);
    match edge {
        Edge::Right => near_r,
        Edge::Left => near_l,
        Edge::Top => near_t,
        Edge::Bottom => near_b,
        Edge::TopLeft => corner(l, t),
        Edge::TopRight => corner(r, t),
        Edge::BottomLeft => corner(l, b),
        Edge::BottomRight => corner(r, b),
    }
}

fn grown(r: Rect, by: f64) -> (f64, f64, f64, f64) {
    (r.x as f64 - by, r.y as f64 - by, (r.x + r.w) as f64 + by, (r.y + r.h) as f64 + by)
}

/// Soft ease-in-out (sine): starts and ends gently.
fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    (1.0 - (std::f32::consts::PI * t).cos()) / 2.0
}

impl Reveal {
    pub fn new() -> Self {
        Reveal { phase: Phase::Hidden, edge_since: None, away_since: None, tucked: false, focus_pending: false, left_spot: false, reached: false, anim_ms: SLIDE_MS }
    }

    fn start_showing(&mut self, now: u64) {
        // Turned around halfway out: carry on from there.
        let done = match self.phase {
            Phase::Hiding { since_ms } => self.anim_ms.saturating_sub(now.saturating_sub(since_ms)),
            _ => 0,
        };
        self.phase = Phase::Showing { since_ms: now.saturating_sub(done) };
        self.focus_pending = true;
        self.away_since = None;
        self.left_spot = false;
        self.reached = false;
    }

    pub fn tick(&mut self, edge: Edge, i: &Inputs) {
        let now = i.now_ms;
        self.anim_ms = if i.detached { FADE_MS } else { SLIDE_MS };
        let at_edge = in_edge_zone(edge, i.monitor, i.pointer);
        if at_edge {
            self.edge_since.get_or_insert(now);
        } else {
            self.edge_since = None;
        }
        let dwelled = self.edge_since.is_some_and(|s| now.saturating_sub(s) >= DWELL_MS);

        match self.phase {
            Phase::Hidden => {
                if !at_edge {
                    self.tucked = false;
                } else if dwelled && !self.tucked {
                    self.start_showing(now);
                }
            }
            Phase::Showing { since_ms } => {
                if now.saturating_sub(since_ms) >= self.anim_ms {
                    self.phase = Phase::Shown;
                }
            }
            Phase::Shown => {
                self.left_spot |= !at_edge;
                if i.pinned && self.left_spot && dwelled {
                    // Pinned: the hot spot toggles it, so touching it again slides it away.
                    self.tuck(now);
                } else if i.pinned {
                    self.away_since = None;
                } else if !i.app_focused {
                    self.phase = Phase::Hiding { since_ms: now };
                } else {
                    let (l, t, r, b) = grown(i.panel, LEAVE_MARGIN_PX);
                    let (x, y) = i.pointer;
                    let inside = x >= l && x < r && y >= t && y < b;
                    self.reached |= inside;
                    let grace = if i.detached && !self.reached { REACH_MS } else { LEAVE_GRACE_MS };
                    // The hot spot can lie outside the panel now that it's smaller than the screen
                    // (a corner over the taskbar, an edge above it); resting there must not hide it.
                    if inside || at_edge || i.editing {
                        self.away_since = None;
                    } else {
                        let since = *self.away_since.get_or_insert(now);
                        if now.saturating_sub(since) >= grace {
                            self.phase = Phase::Hiding { since_ms: now };
                        }
                    }
                }
            }
            Phase::Hiding { since_ms } => {
                let back = i.app_focused && (at_edge || i.panel.contains(i.pointer.0, i.pointer.1));
                if back && !self.tucked {
                    self.start_showing(now);
                } else if now.saturating_sub(since_ms) >= self.anim_ms {
                    self.phase = Phase::Hidden;
                }
            }
        }
    }

    /// 0.0 hidden … 1.0 shown, eased.
    pub fn progress(&self, now_ms: u64) -> f32 {
        let t = |since: u64| now_ms.saturating_sub(since) as f32 / self.anim_ms as f32;
        match self.phase {
            Phase::Hidden => 0.0,
            Phase::Shown => 1.0,
            Phase::Showing { since_ms } => ease(t(since_ms)),
            Phase::Hiding { since_ms } => 1.0 - ease(t(since_ms)),
        }
    }

    /// True once after the panel starts showing.
    pub fn wants_focus(&mut self) -> bool {
        std::mem::take(&mut self.focus_pending)
    }

    pub fn tuck(&mut self, now_ms: u64) {
        self.phase = Phase::Hiding { since_ms: now_ms };
        self.tucked = true;
        self.away_since = None;
    }

    pub fn show_now(&mut self, now_ms: u64) {
        self.tucked = false;
        if !matches!(self.phase, Phase::Shown | Phase::Showing { .. }) {
            self.start_showing(now_ms);
        }
    }
}

/// Where the panel sits when fully shown: `w`×`h` (shrunk to fit) inside the work `area`, against
/// the hot spot's side or corner, centred along a side.
pub fn shown_rect(edge: Edge, area: Rect, w: i32, h: i32) -> Rect {
    let (w, h) = (w.min(area.w), h.min(area.h));
    let (l, r, cx) = (area.x, area.x + area.w - w, area.x + (area.w - w) / 2);
    let (t, b, cy) = (area.y, area.y + area.h - h, area.y + (area.h - h) / 2);
    let (x, y) = match edge {
        Edge::Right => (r, cy),
        Edge::Left => (l, cy),
        Edge::Top => (cx, t),
        Edge::Bottom => (cx, b),
        Edge::TopLeft => (l, t),
        Edge::TopRight => (r, t),
        Edge::BottomLeft => (l, b),
        Edge::BottomRight => (r, b),
    };
    Rect { x, y, w, h }
}

/// A detached panel, moved as little as needed to be whole inside the work `area`.
pub fn float_rect((x, y): (i32, i32), area: Rect, w: i32, h: i32) -> Rect {
    let (w, h) = (w.min(area.w), h.min(area.h));
    Rect { x: x.clamp(area.x, area.x + area.w - w), y: y.clamp(area.y, area.y + area.h - h), w, h }
}

/// The panel when fully shown, on a screen with this work `area` and scale.
pub fn panel_rect(s: &Settings, area: Rect, scale: f64) -> Rect {
    let px = |v: u32| (v as f64 * scale).round() as i32;
    let (w, h) = (px(s.panel_width), px(s.panel_height));
    match s.float_at {
        Some(at) if s.detached => float_rect(at, area, w, h),
        _ => shown_rect(s.edge, area, w, h),
    }
}

/// Window position at slide `progress`: it slides out past the monitor's edge, sideways for
/// left/right sides and corners, vertically for top/bottom.
pub fn panel_pos(edge: Edge, monitor: Rect, shown: Rect, progress: f32) -> (i32, i32) {
    let hidden = match edge {
        Edge::Top => (shown.x, monitor.y - shown.h),
        Edge::Bottom => (shown.x, monitor.y + monitor.h),
        e if e.strip_left() => (monitor.x - shown.w, shown.y),
        _ => (monitor.x + monitor.w, shown.y),
    };
    let p = progress.clamp(0.0, 1.0);
    let lerp = |a: i32, b: i32| a + ((b - a) as f32 * p).round() as i32;
    (lerp(hidden.0, shown.x), lerp(hidden.1, shown.y))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MON: Rect = Rect { x: 0, y: 0, w: 1920, h: 1080 };
    fn panel() -> Rect { Rect { x: 1440, y: 0, w: 480, h: 1080 } }
    fn inp(now_ms: u64, pointer: (f64, f64)) -> Inputs {
        Inputs { now_ms, pointer, monitor: MON, panel: panel(), editing: false, pinned: false, app_focused: true, detached: false }
    }
    fn is_showing(p: Phase) -> bool { matches!(p, Phase::Showing { .. }) }
    fn is_hiding(p: Phase) -> bool { matches!(p, Phase::Hiding { .. }) }
    /// Drives the machine at 10 ms steps over [from, to] with inputs from `f`.
    fn run(r: &mut Reveal, edge: Edge, from: u64, to: u64, f: impl Fn(u64) -> Inputs) {
        let mut t = from;
        while t <= to { r.tick(edge, &f(t)); t += 10; }
    }
    /// A Reveal that is Shown at t=400 with the pointer at the edge.
    fn shown() -> Reveal {
        let mut r = Reveal::new();
        run(&mut r, Edge::Right, 0, 400, |t| inp(t, (1919.0, 500.0)));
        assert_eq!(r.phase, Phase::Shown);
        r.wants_focus();
        r
    }

    #[test]
    fn reveals_after_dwell_on_right_edge() {
        let mut r = Reveal::new();
        r.tick(Edge::Right, &inp(0, (1919.0, 500.0)));
        assert_eq!(r.phase, Phase::Hidden);
        r.tick(Edge::Right, &inp(50, (1919.0, 500.0)));
        assert_eq!(r.phase, Phase::Hidden);
        r.tick(Edge::Right, &inp(110, (1919.0, 500.0)));
        assert!(is_showing(r.phase));
        r.tick(Edge::Right, &inp(400, (1919.0, 500.0)));
        assert_eq!(r.phase, Phase::Shown);
    }

    #[test]
    fn brief_touch_does_not_reveal() {
        let mut r = Reveal::new();
        r.tick(Edge::Right, &inp(0, (1919.0, 500.0)));
        r.tick(Edge::Right, &inp(50, (1000.0, 500.0)));
        r.tick(Edge::Right, &inp(120, (1919.0, 500.0)));
        r.tick(Edge::Right, &inp(200, (1919.0, 500.0)));
        assert_eq!(r.phase, Phase::Hidden);
    }

    #[test]
    fn pointer_on_other_monitor_does_not_reveal() {
        let mut r = Reveal::new();
        run(&mut r, Edge::Right, 0, 1000, |t| inp(t, (1925.0, 500.0)));
        assert_eq!(r.phase, Phase::Hidden);
        // Above or below the monitor's vertical span doesn't count either.
        run(&mut r, Edge::Right, 1000, 2000, |t| inp(t, (1919.0, 1200.0)));
        assert_eq!(r.phase, Phase::Hidden);
    }

    #[test]
    fn left_edge_setting_ignores_right_edge() {
        let mut r = Reveal::new();
        run(&mut r, Edge::Left, 0, 500, |t| inp(t, (1919.0, 500.0)));
        assert_eq!(r.phase, Phase::Hidden);
        run(&mut r, Edge::Left, 600, 710, |t| inp(t, (0.0, 500.0)));
        assert!(is_showing(r.phase));
    }

    #[test]
    fn hides_after_leave_grace() {
        let mut r = shown();
        r.tick(Edge::Right, &inp(1000, (100.0, 500.0)));
        r.tick(Edge::Right, &inp(1300, (100.0, 500.0)));
        assert_eq!(r.phase, Phase::Shown);
        r.tick(Edge::Right, &inp(1410, (100.0, 500.0)));
        assert!(is_hiding(r.phase));
        r.tick(Edge::Right, &inp(1700, (100.0, 500.0)));
        assert_eq!(r.phase, Phase::Hidden);
    }

    #[test]
    fn small_overshoot_within_margin_keeps_it() {
        let mut r = shown();
        run(&mut r, Edge::Right, 1000, 3000, |t| inp(t, (1435.0, 500.0)));
        assert_eq!(r.phase, Phase::Shown);
    }

    #[test]
    fn resting_on_hot_spot_outside_panel_keeps_it() {
        // Panel 480x720 centred on the right edge; the pointer sits on the edge below it.
        let p = Rect { x: 1440, y: 156, w: 480, h: 720 };
        let mut r = Reveal::new();
        run(&mut r, Edge::Right, 0, 400, |t| Inputs { panel: p, ..inp(t, (1919.0, 1000.0)) });
        assert_eq!(r.phase, Phase::Shown);
        run(&mut r, Edge::Right, 400, 3000, |t| Inputs { panel: p, ..inp(t, (1919.0, 1000.0)) });
        assert_eq!(r.phase, Phase::Shown);
        // Same for a corner hot spot over the taskbar.
        let p = Rect { x: 1440, y: 312, w: 480, h: 720 };
        let mut r = Reveal::new();
        run(&mut r, Edge::BottomRight, 0, 3000, |t| Inputs { panel: p, ..inp(t, (1919.0, 1079.0)) });
        assert_eq!(r.phase, Phase::Shown);
    }

    #[test]
    fn stays_open_while_editing() {
        let mut r = shown();
        run(&mut r, Edge::Right, 1000, 6000, |t| Inputs { editing: true, ..inp(t, (100.0, 500.0)) });
        assert_eq!(r.phase, Phase::Shown);
    }

    #[test]
    fn stays_open_while_pinned() {
        let mut r = shown();
        run(&mut r, Edge::Right, 1000, 6000, |t| Inputs { pinned: true, ..inp(t, (100.0, 500.0)) });
        assert_eq!(r.phase, Phase::Shown);
        // Pinned also survives clicking into another app.
        run(&mut r, Edge::Right, 6000, 7000, |t| Inputs { pinned: true, app_focused: false, ..inp(t, (100.0, 500.0)) });
        assert_eq!(r.phase, Phase::Shown);
    }

    #[test]
    fn pinned_panel_tucks_on_fresh_hot_spot_touch() {
        let mut r = shown(); // pointer still on the edge from opening it
        run(&mut r, Edge::Right, 1000, 2000, |t| Inputs { pinned: true, ..inp(t, (1919.0, 500.0)) });
        assert_eq!(r.phase, Phase::Shown, "the touch that opened it doesn't close it");
        run(&mut r, Edge::Right, 2000, 3000, |t| Inputs { pinned: true, ..inp(t, (100.0, 500.0)) });
        assert_eq!(r.phase, Phase::Shown, "pinned: leaving keeps it");
        r.tick(Edge::Right, &Inputs { pinned: true, ..inp(3010, (1919.0, 500.0)) });
        assert_eq!(r.phase, Phase::Shown, "a brush is not enough");
        run(&mut r, Edge::Right, 3020, 3500, |t| Inputs { pinned: true, ..inp(t, (1919.0, 500.0)) });
        assert_eq!(r.phase, Phase::Hidden, "touching the hot spot again tucks it");
        run(&mut r, Edge::Right, 3500, 4500, |t| Inputs { pinned: true, ..inp(t, (1919.0, 500.0)) });
        assert_eq!(r.phase, Phase::Hidden, "and it doesn't bounce back while the pointer stays");
        r.tick(Edge::Right, &inp(4600, (100.0, 500.0)));
        run(&mut r, Edge::Right, 4700, 4900, |t| Inputs { pinned: true, ..inp(t, (1919.0, 500.0)) });
        assert!(matches!(r.phase, Phase::Showing { .. } | Phase::Shown), "next touch opens it again");
    }

    #[test]
    fn hides_immediately_when_app_loses_focus() {
        let mut r = shown();
        r.tick(Edge::Right, &Inputs { app_focused: false, editing: true, ..inp(1000, (1600.0, 500.0)) });
        assert!(is_hiding(r.phase));
    }

    #[test]
    fn hiding_reverses_when_pointer_returns() {
        let mut r = shown();
        run(&mut r, Edge::Right, 1000, 1410, |t| inp(t, (100.0, 500.0)));
        assert!(is_hiding(r.phase));
        r.tick(Edge::Right, &inp(1450, (1600.0, 500.0)));
        assert!(is_showing(r.phase));
    }

    #[test]
    fn tuck_hides_and_needs_fresh_edge_touch() {
        let mut r = shown();
        r.tuck(1000);
        assert!(is_hiding(r.phase));
        run(&mut r, Edge::Right, 1000, 1300, |t| inp(t, (1919.0, 500.0)));
        assert_eq!(r.phase, Phase::Hidden);
        run(&mut r, Edge::Right, 1300, 2200, |t| inp(t, (1919.0, 500.0)));
        assert_eq!(r.phase, Phase::Hidden);
        r.tick(Edge::Right, &inp(2300, (1000.0, 500.0)));
        run(&mut r, Edge::Right, 2400, 2510, |t| inp(t, (1919.0, 500.0)));
        assert!(is_showing(r.phase));
    }

    #[test]
    fn tuck_with_pointer_over_panel_does_not_bounce_back() {
        let mut r = shown();
        r.tuck(1000);
        run(&mut r, Edge::Right, 1000, 1500, |t| inp(t, (1600.0, 500.0)));
        assert_eq!(r.phase, Phase::Hidden);
    }

    #[test]
    fn show_now_reveals_from_hidden() {
        let mut r = Reveal::new();
        r.show_now(5);
        assert!(is_showing(r.phase));
        assert!(r.wants_focus());
    }

    #[test]
    fn wants_focus_once_on_show() {
        let mut r = Reveal::new();
        run(&mut r, Edge::Right, 0, 110, |t| inp(t, (1919.0, 500.0)));
        assert!(r.wants_focus());
        assert!(!r.wants_focus());
    }

    #[test]
    fn progress_runs_zero_to_one() {
        let mut r = Reveal::new();
        assert_eq!(r.progress(0), 0.0);
        r.show_now(1000);
        assert_eq!(r.progress(1000), 0.0);
        assert!(r.progress(1065) < 0.25, "soft start");
        assert!((r.progress(1130) - 0.5).abs() < 1e-3, "halfway at half time");
        assert!(r.progress(1195) > 0.75, "soft finish");
        assert_eq!(r.progress(1260), 1.0);
        assert_eq!(r.progress(5000), 1.0);
    }

    #[test]
    fn corner_hot_spot_only_fires_in_its_corner() {
        let mut r = Reveal::new();
        run(&mut r, Edge::TopRight, 0, 500, |t| inp(t, (1919.0, 500.0)));
        assert_eq!(r.phase, Phase::Hidden, "middle of the right edge is not the corner");
        run(&mut r, Edge::TopRight, 600, 710, |t| inp(t, (1917.0, 2.0)));
        assert!(is_showing(r.phase));
        let mut r = Reveal::new();
        run(&mut r, Edge::BottomLeft, 0, 110, |t| inp(t, (0.0, 1079.0)));
        assert!(is_showing(r.phase));
    }

    #[test]
    fn top_and_bottom_edges() {
        let mut r = Reveal::new();
        run(&mut r, Edge::Bottom, 0, 110, |t| inp(t, (900.0, 1079.0)));
        assert!(is_showing(r.phase));
        let mut r = Reveal::new();
        run(&mut r, Edge::Top, 0, 500, |t| inp(t, (900.0, 1079.0)));
        assert_eq!(r.phase, Phase::Hidden);
    }

    // A 1920x1080 monitor whose taskbar takes the bottom 48 px.
    const AREA: Rect = Rect { x: 0, y: 0, w: 1920, h: 1032 };

    #[test]
    fn shown_rect_stays_in_work_area() {
        assert_eq!(shown_rect(Edge::Right, AREA, 480, 720), Rect { x: 1440, y: 156, w: 480, h: 720 });
        assert_eq!(shown_rect(Edge::BottomLeft, AREA, 480, 720), Rect { x: 0, y: 312, w: 480, h: 720 });
        assert_eq!(shown_rect(Edge::Top, AREA, 480, 720), Rect { x: 720, y: 0, w: 480, h: 720 });
        // Too big: shrunk to the work area, never over the taskbar.
        assert_eq!(shown_rect(Edge::Bottom, AREA, 3000, 2000), AREA);
    }

    #[test]
    fn detached_panel_waits_for_the_pointer_then_hides_as_usual() {
        let p = Rect { x: 300, y: 200, w: 480, h: 720 };
        let at = |t, pointer| Inputs { panel: p, detached: true, ..inp(t, pointer) };
        let mut r = Reveal::new();
        run(&mut r, Edge::TopRight, 0, 300, |t| at(t, (1919.0, 0.0)));
        assert_eq!(r.phase, Phase::Shown, "the corner opens it, quicker than a slide");
        run(&mut r, Edge::TopRight, 310, 2500, |t| at(t, (1200.0, 100.0)));
        assert_eq!(r.phase, Phase::Shown, "on the way to it");
        run(&mut r, Edge::TopRight, 2510, 2600, |t| at(t, (500.0, 400.0)));
        run(&mut r, Edge::TopRight, 2610, 3300, |t| at(t, (1200.0, 100.0)));
        assert_eq!(r.phase, Phase::Hidden, "left after being on it");
        // Never reached: it goes by itself.
        run(&mut r, Edge::TopRight, 4000, 4300, |t| at(t, (1919.0, 0.0)));
        assert_eq!(r.phase, Phase::Shown);
        run(&mut r, Edge::TopRight, 4310, 7600, |t| at(t, (1200.0, 100.0)));
        assert_eq!(r.phase, Phase::Hidden);
    }

    #[test]
    fn turning_back_halfway_does_not_jump() {
        let mut r = shown();
        run(&mut r, Edge::Right, 1000, 1410, |t| inp(t, (100.0, 500.0)));
        let before = r.progress(1500);
        r.tick(Edge::Right, &inp(1500, (1600.0, 500.0)));
        assert!(is_showing(r.phase));
        assert!((r.progress(1500) - before).abs() < 0.01, "{before} {}", r.progress(1500));
    }

    #[test]
    fn detached_panel_stays_whole_on_screen() {
        let mut s = Settings { edge: Edge::BottomRight, float_at: Some((300, 200)), ..Settings::default() };
        assert_eq!(panel_rect(&s, AREA, 1.0), Rect { x: 1440, y: 312, w: 480, h: 720 }, "attached: the spot is only remembered");
        s.detached = true;
        assert_eq!(panel_rect(&s, AREA, 1.0), Rect { x: 300, y: 200, w: 480, h: 720 });
        assert_eq!(panel_rect(&s, AREA, 1.5), Rect { x: 300, y: 0, w: 720, h: 1032 });
        s.float_at = Some((-500, 5000));
        assert_eq!(panel_rect(&s, AREA, 1.0), Rect { x: 0, y: 312, w: 480, h: 720 });
    }

    #[test]
    fn panel_pos_slides_from_its_side() {
        let s = shown_rect(Edge::Right, AREA, 480, 720);
        assert_eq!(panel_pos(Edge::Right, MON, s, 0.0), (1920, 156));
        assert_eq!(panel_pos(Edge::Right, MON, s, 1.0), (1440, 156));
        let s = shown_rect(Edge::TopLeft, AREA, 480, 720);
        assert_eq!(panel_pos(Edge::TopLeft, MON, s, 0.0), (-480, 0));
        let s = shown_rect(Edge::Bottom, AREA, 480, 720);
        assert_eq!(panel_pos(Edge::Bottom, MON, s, 0.0), (720, 1080));
        assert_eq!(panel_pos(Edge::Bottom, MON, s, 1.0), (720, 312));
        let second = Rect { x: 1920, y: 0, w: 2560, h: 1440 };
        let s = shown_rect(Edge::Right, second, 480, 720);
        assert_eq!(panel_pos(Edge::Right, second, s, 1.0), (4000, 360));
    }
}
