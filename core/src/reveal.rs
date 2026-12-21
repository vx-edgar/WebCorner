//! When the panel slides in and out. Pure: the app feeds it pointer and focus each tick.
pub use crate::layout::Rect;
use crate::session::Edge;

pub const EDGE_PX: f64 = 2.0;
pub const DWELL_MS: u64 = 100;
pub const LEAVE_GRACE_MS: u64 = 400;
pub const SLIDE_MS: u64 = 180;
pub const LEAVE_MARGIN_PX: f64 = 8.0;

pub struct Inputs {
    pub now_ms: u64,
    pub pointer: (f64, f64),
    pub monitor: Rect,
    /// The panel's on-screen rect when fully shown.
    pub panel: Rect,
    pub editing: bool,
    pub popup_open: bool,
    /// The Stay button.
    pub pinned: bool,
    pub app_focused: bool,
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
}

impl Default for Reveal {
    fn default() -> Self {
        Self::new()
    }
}

fn in_edge_zone(edge: Edge, m: Rect, (x, y): (f64, f64)) -> bool {
    let (top, bottom) = (m.y as f64, (m.y + m.h) as f64);
    if y < top || y >= bottom {
        return false;
    }
    match edge {
        Edge::Right => {
            let r = (m.x + m.w) as f64;
            x >= r - EDGE_PX && x < r
        }
        Edge::Left => {
            let l = m.x as f64;
            x >= l && x < l + EDGE_PX
        }
    }
}

fn grown(r: Rect, by: f64) -> (f64, f64, f64, f64) {
    (r.x as f64 - by, r.y as f64 - by, (r.x + r.w) as f64 + by, (r.y + r.h) as f64 + by)
}

fn ease_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

impl Reveal {
    pub fn new() -> Self {
        Reveal { phase: Phase::Hidden, edge_since: None, away_since: None, tucked: false, focus_pending: false }
    }

    fn start_showing(&mut self, now: u64) {
        self.phase = Phase::Showing { since_ms: now };
        self.focus_pending = true;
        self.away_since = None;
    }

    pub fn tick(&mut self, edge: Edge, i: &Inputs) {
        let now = i.now_ms;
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
                if now.saturating_sub(since_ms) >= SLIDE_MS {
                    self.phase = Phase::Shown;
                }
            }
            Phase::Shown => {
                if i.pinned || i.popup_open {
                    self.away_since = None;
                } else if !i.app_focused {
                    self.phase = Phase::Hiding { since_ms: now };
                } else {
                    let (l, t, r, b) = grown(i.panel, LEAVE_MARGIN_PX);
                    let (x, y) = i.pointer;
                    let inside = x >= l && x < r && y >= t && y < b;
                    if inside || i.editing {
                        self.away_since = None;
                    } else {
                        let since = *self.away_since.get_or_insert(now);
                        if now.saturating_sub(since) >= LEAVE_GRACE_MS {
                            self.phase = Phase::Hiding { since_ms: now };
                        }
                    }
                }
            }
            Phase::Hiding { since_ms } => {
                let back = i.app_focused && (at_edge || i.panel.contains(i.pointer.0, i.pointer.1));
                if back && !self.tucked {
                    self.start_showing(now);
                } else if now.saturating_sub(since_ms) >= SLIDE_MS {
                    self.phase = Phase::Hidden;
                }
            }
        }
    }

    /// 0.0 hidden … 1.0 shown, eased.
    pub fn progress(&self, now_ms: u64) -> f32 {
        let t = |since: u64| now_ms.saturating_sub(since) as f32 / SLIDE_MS as f32;
        match self.phase {
            Phase::Hidden => 0.0,
            Phase::Shown => 1.0,
            Phase::Showing { since_ms } => ease_out(t(since_ms)),
            Phase::Hiding { since_ms } => 1.0 - ease_out(t(since_ms)),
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

/// Window x for a panel of `width` on `monitor` at slide `progress`.
pub fn panel_x(edge: Edge, monitor: Rect, width: i32, progress: f32) -> i32 {
    let travel = (width as f32 * progress.clamp(0.0, 1.0)).round() as i32;
    match edge {
        Edge::Right => monitor.x + monitor.w - travel,
        Edge::Left => monitor.x - width + travel,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MON: Rect = Rect { x: 0, y: 0, w: 1920, h: 1080 };
    fn panel() -> Rect { Rect { x: 1440, y: 0, w: 480, h: 1080 } }
    fn inp(now_ms: u64, pointer: (f64, f64)) -> Inputs {
        Inputs { now_ms, pointer, monitor: MON, panel: panel(), editing: false, popup_open: false, pinned: false, app_focused: true }
    }
    fn is_showing(p: Phase) -> bool { matches!(p, Phase::Showing { .. }) }
    fn is_hiding(p: Phase) -> bool { matches!(p, Phase::Hiding { .. }) }
    /// Drives the machine at 10 ms steps over [from, to] with inputs from `f`.
    fn run(r: &mut Reveal, edge: Edge, from: u64, to: u64, f: impl Fn(u64) -> Inputs) {
        let mut t = from;
        while t <= to { r.tick(edge, &f(t)); t += 10; }
    }
    /// A Reveal that is Shown at t=300 with the pointer at the edge.
    fn shown() -> Reveal {
        let mut r = Reveal::new();
        run(&mut r, Edge::Right, 0, 300, |t| inp(t, (1919.0, 500.0)));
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
        r.tick(Edge::Right, &inp(300, (1919.0, 500.0)));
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
        r.tick(Edge::Right, &inp(1600, (100.0, 500.0)));
        assert_eq!(r.phase, Phase::Hidden);
    }

    #[test]
    fn small_overshoot_within_margin_keeps_it() {
        let mut r = shown();
        run(&mut r, Edge::Right, 1000, 3000, |t| inp(t, (1435.0, 500.0)));
        assert_eq!(r.phase, Phase::Shown);
    }

    #[test]
    fn stays_open_while_editing() {
        let mut r = shown();
        run(&mut r, Edge::Right, 1000, 6000, |t| Inputs { editing: true, ..inp(t, (100.0, 500.0)) });
        assert_eq!(r.phase, Phase::Shown);
    }

    #[test]
    fn stays_open_while_popup_or_pinned() {
        let mut r = shown();
        run(&mut r, Edge::Right, 1000, 6000, |t| Inputs { popup_open: true, ..inp(t, (100.0, 500.0)) });
        assert_eq!(r.phase, Phase::Shown);
        let mut r = shown();
        run(&mut r, Edge::Right, 1000, 6000, |t| Inputs { pinned: true, ..inp(t, (100.0, 500.0)) });
        assert_eq!(r.phase, Phase::Shown);
        // Pinned also survives clicking into another app.
        run(&mut r, Edge::Right, 6000, 7000, |t| Inputs { pinned: true, app_focused: false, ..inp(t, (100.0, 500.0)) });
        assert_eq!(r.phase, Phase::Shown);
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
        run(&mut r, Edge::Right, 1000, 1200, |t| inp(t, (1919.0, 500.0)));
        assert_eq!(r.phase, Phase::Hidden);
        run(&mut r, Edge::Right, 1200, 2200, |t| inp(t, (1919.0, 500.0)));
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
        let mid = r.progress(1090);
        assert!(mid > 0.5 && mid < 1.0, "ease-out is past halfway at half time: {mid}");
        assert_eq!(r.progress(1180), 1.0);
        assert_eq!(r.progress(5000), 1.0);
    }

    #[test]
    fn panel_x_positions() {
        assert_eq!(panel_x(Edge::Right, MON, 480, 0.0), 1920);
        assert_eq!(panel_x(Edge::Right, MON, 480, 1.0), 1440);
        assert_eq!(panel_x(Edge::Left, MON, 480, 0.0), -480);
        assert_eq!(panel_x(Edge::Left, MON, 480, 1.0), 0);
        let second = Rect { x: 1920, y: 0, w: 2560, h: 1440 };
        assert_eq!(panel_x(Edge::Right, second, 480, 1.0), 4000);
    }
}
