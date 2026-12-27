//! Per-OS bits. Each module provides the same functions.
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::*;

#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
pub use windows::*;

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod other;
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub use other::*;

/// Where the chrome shows while a menu floats over the pages: everywhere but the panes, plus the menu.
pub struct Cut<'a> {
    pub size: (i32, i32),
    pub panes: &'a [drift_core::layout::Rect],
    #[cfg_attr(target_os = "linux", allow(dead_code))]
    pub pane_radius: i32,
    pub menu: drift_core::layout::Rect,
    #[cfg_attr(target_os = "linux", allow(dead_code))]
    pub menu_radius: i32,
}
