//! The small always-on-top window that shows running downloads, even while the panel is tucked away.
use crate::{platform, units, UserEvent};
use drift_core::layout::Rect;
use tao::event_loop::{EventLoopProxy, EventLoopWindowTarget};
use tao::window::{Window, WindowBuilder};
use wry::{WebView, WebViewBuilder};

const W: f64 = 280.0;
const ROW: f64 = 50.0;
const MARGIN: f64 = 16.0;

pub struct Widget {
    window: Window,
    view: WebView,
    rows: usize,
    /// The work area it was placed in, and the scale it was last sized for.
    area: Option<Rect>,
    scale: f64,
}

impl Widget {
    pub fn open(target: &EventLoopWindowTarget<UserEvent>, proxy: &EventLoopProxy<UserEvent>) -> Option<Widget> {
        let builder = WindowBuilder::new()
            .with_title("WebPad downloads")
            .with_decorations(false)
            .with_always_on_top(true)
            .with_resizable(false)
            .with_transparent(true)
            .with_focusable(false) // clicking it must not take focus, which would tuck the panel
            .with_visible_on_all_workspaces(true)
            .with_inner_size(units::size(1, 1));
        let window = platform::window_builder(builder).build(target).ok()?;
        platform::keep_visible(&window);
        let p = proxy.clone();
        let view = crate::platform::scrollbars(WebViewBuilder::new())
            .with_html(include_str!("../assets/widget.html"))
            .with_transparent(true)
            .with_bounds(units::bounds(Rect { x: 0, y: 0, w: 1, h: 1 }))
            .with_ipc_handler(move |req| {
                let _ = p.send_event(UserEvent::Ipc(req.body().clone()));
            })
            .build_as_child(&window)
            .ok()?;
        Some(Widget { window, view, rows: 0, area: None, scale: 0.0 })
    }

    /// Show `rows` running downloads from the downloads list JSON, sized to fit, at the work area's bottom-right
    /// (then kept where the user dragged it, until the screen itself changes).
    pub fn show(&mut self, json: &str, rows: usize, area: Rect, scale: f64) {
        let moved = self.area != Some(area);
        // Once placed, it may have been dragged to a screen with another scale.
        let scale = if moved { scale } else { units::scale_of(&self.window) };
        let px = |v: f64| (v * scale).round() as i32;
        if moved || rows != self.rows || scale != self.scale {
            let (w, h) = (px(W), px(16.0 + ROW * rows as f64));
            if moved {
                self.window.set_outer_position(units::pos(area.x + area.w - w - px(MARGIN), area.y + area.h - h - px(MARGIN)));
            }
            self.window.set_inner_size(units::size(w, h));
            let _ = self.view.set_bounds(units::bounds(Rect { x: 0, y: 0, w, h }));
            self.window.set_visible(true);
            platform::fix_scale(&self.view, scale);
            (self.rows, self.area, self.scale) = (rows, Some(area), scale);
        }
        let _ = self.view.evaluate_script(&format!("render({json})"));
    }

    pub fn drag(&self) {
        let _ = self.window.drag_window();
    }
}
