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

pub fn set_opacity(window: &tao::window::Window, p: f32) {
    use gtk::prelude::WidgetExt;
    use tao::platform::unix::WindowExtUnix;
    // The X window itself: GTK's own opacity leaves out the web views, which are X windows inside it.
    if let Some(w) = window.gtk_window().window() {
        w.set_opacity(p as f64);
    }
}
pub fn cloak(_window: &tao::window::Window, _on: bool) {}
/// X is asked directly: GDK looks up the window under the pointer too, and dies when that one just closed.
pub fn mouse_down() -> bool {
    use x11_dl::xlib;
    thread_local! {
        static X: Option<(xlib::Xlib, *mut xlib::Display)> = (|| {
            let x = xlib::Xlib::open().ok()?;
            let d = unsafe { (x.XOpenDisplay)(std::ptr::null()) };
            (!d.is_null()).then_some((x, d))
        })();
    }
    X.with(|x| {
        let Some((x, d)) = x else { return false };
        let (mut root, mut child, mut rx, mut ry, mut wx, mut wy, mut mask) = (0, 0, 0, 0, 0, 0, 0);
        unsafe { (x.XQueryPointer)(*d, (x.XDefaultRootWindow)(*d), &mut root, &mut child, &mut rx, &mut ry, &mut wx, &mut wy, &mut mask) };
        mask & xlib::Button1Mask != 0
    })
}

/// macOS only: there a site's pop-up opens under the panel.
pub fn raise_popups() {}
pub fn monitor_name(m: &tao::monitor::MonitorHandle) -> String {
    m.name().unwrap_or_default()
}
pub fn work_area(m: drift_core::layout::Rect) -> drift_core::layout::Rect {
    m
}
pub fn set_open_at_login(_on: bool) {}
pub fn attach_keys(_view: &wry::WebView, _proxy: &EventLoopProxy<UserEvent>) {}
pub fn full_frame_rate(_view: &wry::WebView) {}
pub fn keep_awake(_view: &wry::WebView, _awake: bool) {}
pub fn rest(_view: &wry::WebView, _on: bool) {}
pub fn memory_left() -> super::MemoryLeft {
    super::MemoryLeft::Fine
}
pub fn page_memory(_view: &wry::WebView) -> Option<u64> {
    None
}

pub fn fix_scale(_view: &wry::WebView, _scale: f64) {}
pub fn edit_menu() {}
pub fn device_name() -> String {
    "This computer".into()
}
pub fn round_corners(_window: &tao::window::Window, _radius: f64) {}
pub fn cover_screen(_window: &tao::window::Window, _on: bool) {}
pub fn keep_visible(_window: &tao::window::Window) {}
pub fn round_view(_view: &wry::WebView, _w: i32, _h: i32, _radius: i32) {}

/// The system already hides scrollbars when not scrolling (macOS default).
pub fn scrollbars(b: wry::WebViewBuilder<'_>) -> wry::WebViewBuilder<'_> {
    b
}

/// See `App::float_menu`. GDK doesn't shape wry's window, so X is asked directly.
pub fn float_chrome(chrome: &wry::WebView, cut: Option<super::Cut>) {
    use gtk::{cairo, prelude::*};
    use wry::WebViewExtUnix;
    use x11_dl::{xfixes::Xlib as XFixes, xlib};
    thread_local! {
        static X: Option<(xlib::Xlib, XFixes, *mut xlib::Display)> = (|| {
            let x = xlib::Xlib::open().ok()?;
            let d = unsafe { (x.XOpenDisplay)(std::ptr::null()) };
            (!d.is_null()).then_some((x, XFixes::open().ok()?, d))
        })();
    }
    let Some(w) = chrome.webview().toplevel().and_then(|t| t.window()) else { return };
    let Ok(xw) = w.clone().downcast::<gdkx11::X11Window>() else { return };
    let region = cut.map(|c| {
        let rect = |x, y, w, h| cairo::RectangleInt::new(x, y, w, h);
        let region = cairo::Region::create_rectangle(&rect(0, 0, c.size.0, c.size.1));
        for p in c.panes {
            let _ = region.subtract_rectangle(&rect(p.x, p.y, p.w, p.h));
        }
        let _ = region.union_rectangle(&rect(c.menu.x, c.menu.y, c.menu.w, c.menu.h));
        region
    });
    X.with(|x| {
        let Some((x, fixes, d)) = x else { return };
        unsafe {
            let shape = region.as_ref().map_or(0, |r| {
                let mut rects: Vec<xlib::XRectangle> = (0..r.num_rectangles())
                    .map(|i| r.rectangle(i))
                    .map(|r| xlib::XRectangle { x: r.x() as i16, y: r.y() as i16, width: r.width() as u16, height: r.height() as u16 })
                    .collect();
                (fixes.XFixesCreateRegion)(*d, rects.as_mut_ptr(), rects.len() as i32)
            });
            (fixes.XFixesSetWindowShapeRegion)(*d, xw.xid(), 0, 0, 0, shape);
            if shape != 0 {
                (fixes.XFixesDestroyRegion)(*d, shape);
            }
            (x.XFlush)(*d);
        }
    });
    if region.is_some() { w.raise() } else { w.lower() }
}

/// Opens a web address in the default browser.
pub fn open_in_browser(url: &str) {
    if let Err(e) = std::process::Command::new("xdg-open").arg(url).spawn() {
        eprintln!("webpad: could not open the default browser: {e}");
    }
}
