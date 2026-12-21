//! Desktop notifications from pads; a click reveals the panel on that tab.
use crate::UserEvent;
use drift_core::session::TabId;
use tao::event_loop::EventLoopProxy;

fn clip(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// Shows the notification on a worker thread (the backends block while waiting for a click).
pub fn show(tab: TabId, id: u64, pad_name: &str, title: &str, body: &str, proxy: EventLoopProxy<UserEvent>) {
    let summary = if title.is_empty() { pad_name.to_string() } else { clip(title, 120) };
    let body = format!("{pad_name}: {}", clip(body, 300));
    std::thread::spawn(move || {
        let shown = notify_rust::Notification::new().appname("WebPad").summary(&summary).body(&body).show();
        match shown {
            Ok(handle) => handle.wait_for_action(|action| {
                if action != "__closed" {
                    let _ = proxy.send_event(UserEvent::NotificationClicked(tab, id));
                }
            }),
            Err(e) => eprintln!("webpad: notification failed: {e}"),
        }
    });
}

/// macOS attributes notifications to a bundle id; use ours, not the default.
pub fn init() {
    #[cfg(target_os = "macos")]
    let _ = notify_rust::set_application("app.webpad.browser");
}
