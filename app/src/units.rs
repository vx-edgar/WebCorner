//! Screen units for the reveal maths. macOS: logical points, because tao reports the pointer with the
//! primary monitor's scale but each monitor's origin with its own, which breaks mixed-DPI setups.
//! Windows: physical pixels, which tao reports consistently there.
use crate::UserEvent;
use drift_core::layout::Rect;
use tao::dpi::{LogicalPosition, LogicalSize, PhysicalPosition, PhysicalSize, Position, Size};
use tao::event_loop::EventLoopWindowTarget;
use tao::monitor::MonitorHandle;
use tao::window::Window;

const LOGICAL: bool = cfg!(target_os = "macos");

pub fn monitor_rect(m: &MonitorHandle) -> Rect {
    let (p, s) = (m.position(), m.size());
    if LOGICAL {
        let (p, s) = (p.to_logical::<f64>(m.scale_factor()), s.to_logical::<f64>(m.scale_factor()));
        Rect { x: p.x.round() as i32, y: p.y.round() as i32, w: s.width.round() as i32, h: s.height.round() as i32 }
    } else {
        Rect { x: p.x, y: p.y, w: s.width as i32, h: s.height as i32 }
    }
}

/// Units per logical pixel for this window, as the system last told it (always 1 on macOS).
pub fn scale_of(window: &Window) -> f64 {
    if LOGICAL { 1.0 } else { window.scale_factor() }
}

/// How many units one logical pixel of panel width takes on this monitor.
pub fn scale(m: &MonitorHandle) -> f64 {
    if LOGICAL { 1.0 } else { m.scale_factor() }
}

pub fn pointer(target: &EventLoopWindowTarget<UserEvent>) -> Option<(f64, f64)> {
    let p = target.cursor_position().ok()?;
    if LOGICAL {
        let primary = target.primary_monitor().map_or(1.0, |m| m.scale_factor());
        let l = p.to_logical::<f64>(primary);
        Some((l.x, l.y))
    } else {
        Some((p.x, p.y))
    }
}

pub fn pos(x: i32, y: i32) -> Position {
    if LOGICAL { LogicalPosition::new(x, y).into() } else { PhysicalPosition::new(x, y).into() }
}

pub fn size(w: i32, h: i32) -> Size {
    let (w, h) = (w.max(1) as u32, h.max(1) as u32);
    if LOGICAL { LogicalSize::new(w, h).into() } else { PhysicalSize::new(w, h).into() }
}

pub fn bounds(r: Rect) -> wry::Rect {
    wry::Rect { position: pos(r.x, r.y), size: size(r.w, r.h) }
}

/// A window size from tao's Resized event, in screen units.
pub fn from_physical(w: &Window, s: PhysicalSize<u32>) -> (i32, i32) {
    if LOGICAL {
        let l = s.to_logical::<f64>(w.scale_factor());
        (l.width.round() as i32, l.height.round() as i32)
    } else {
        (s.width as i32, s.height as i32)
    }
}

/// Where the window is on screen now.
pub fn window_rect(w: &Window) -> Rect {
    let p = w.outer_position().unwrap_or_default();
    let (x, y) = if LOGICAL {
        let l = p.to_logical::<f64>(w.scale_factor());
        (l.x.round() as i32, l.y.round() as i32)
    } else {
        (p.x, p.y)
    };
    let (sw, sh) = from_physical(w, w.outer_size());
    Rect { x, y, w: sw, h: sh }
}
