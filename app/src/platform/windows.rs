use crate::UserEvent;
use tao::event_loop::{EventLoop, EventLoopWindowTarget};
use tao::platform::windows::WindowBuilderExtWindows;
use tao::window::WindowBuilder;

pub fn configure_event_loop(_el: &mut EventLoop<UserEvent>) {}

pub fn window_builder(b: WindowBuilder) -> WindowBuilder {
    b.with_skip_taskbar(true)
}

/// Hiding the window already moves focus to the next window on Windows.
pub fn give_back_focus(_target: &EventLoopWindowTarget<UserEvent>, _had_focus: bool) {}
