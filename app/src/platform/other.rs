use crate::UserEvent;
use tao::event_loop::{EventLoop, EventLoopProxy, EventLoopWindowTarget};
use tao::window::WindowBuilder;

pub fn configure_event_loop(_el: &mut EventLoop<UserEvent>) {}
/// Linux is only a local test harness: a GTK window must be realized (visible) before web views attach.
pub fn window_builder(b: WindowBuilder) -> WindowBuilder {
    b.with_visible(true)
}
pub fn give_back_focus(_target: &EventLoopWindowTarget<UserEvent>, _had_focus: bool) {}
pub fn start_shields(_proxy: &EventLoopProxy<UserEvent>) {}
pub fn compile_rules(_chunks: Vec<String>) {}
pub fn attach_shields(_view: &wry::WebView, _on: bool) {}
pub fn foreground() -> Option<isize> {
    None
}
pub fn hwnd(_window: &tao::window::Window) -> Option<isize> {
    None
}
pub fn before_show(_target: &EventLoopWindowTarget<UserEvent>) {}

/// macOS only: there a site's pop-up opens under the panel.
pub fn raise_popups() {}
pub fn work_area(m: drift_core::layout::Rect) -> drift_core::layout::Rect {
    m
}
pub fn set_open_at_login(_on: bool) {}
pub fn set_opacity(_window: &tao::window::Window, _alpha: f64) {}
pub fn attach_keys(_view: &wry::WebView, _proxy: &EventLoopProxy<UserEvent>) {}
pub fn full_frame_rate(_view: &wry::WebView) {}
pub fn keep_awake(_view: &wry::WebView) {}

pub fn edit_menu() {}
pub fn device_name() -> String {
    "This computer".into()
}
pub fn round_corners(_window: &tao::window::Window, _radius: f64) {}
pub fn keep_visible(_window: &tao::window::Window) {}
pub fn round_view(_view: &wry::WebView, _w: i32, _h: i32, _radius: i32) {}

/// The system already hides scrollbars when not scrolling (macOS default).
pub fn scrollbars(b: wry::WebViewBuilder<'_>) -> wry::WebViewBuilder<'_> {
    b
}
