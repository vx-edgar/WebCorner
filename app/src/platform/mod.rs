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

/// How much memory the computer still has for programs.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(not(any(target_os = "macos", target_os = "windows")), allow(dead_code))]
pub enum MemoryLeft {
    Fine,
    Low,
    VeryLow,
}

impl MemoryLeft {
    /// From bytes free and in total. macOS says it itself.
    #[cfg(any(windows, test))]
    pub fn of(free: u64, total: u64) -> Self {
        let share = total.min(16 << 30);
        if free < share / 20 { Self::VeryLow } else if free < share / 10 { Self::Low } else { Self::Fine }
    }
}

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
