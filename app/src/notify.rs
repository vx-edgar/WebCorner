//! Desktop notifications from pads, in the Windows and macOS notification centers. A click reveals
//! the panel on that tab and runs the page's own click handler (which opens the chat); a reply
//! typed in the notification goes to the page as `UserEvent::NotificationReply`.
use crate::UserEvent;
use drift_core::session::TabId;
use tao::event_loop::EventLoopProxy;

fn clip(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// macOS keeps notifications until they're cleared, and each has a thread waiting for its click. Past
/// this many, the oldest leaves the notification center, which ends its wait.
#[cfg(target_os = "macos")]
const MOST_WAITING: usize = 50;

#[cfg(target_os = "macos")]
fn drop_oldest() {
    use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};
    unsafe {
        let center: Option<Retained<AnyObject>> = msg_send![class!(NSUserNotificationCenter), defaultUserNotificationCenter];
        let Some(center) = center else { return };
        let shown: Retained<objc2_foundation::NSArray<AnyObject>> = msg_send![&*center, deliveredNotifications];
        let at = |n: &AnyObject| -> f64 {
            let d: Option<Retained<AnyObject>> = msg_send![n, actualDeliveryDate];
            d.map_or(f64::MAX, |d| msg_send![&*d, timeIntervalSince1970])
        };
        if let Some(old) = shown.iter().min_by(|a, b| at(a).total_cmp(&at(b))) {
            let _: () = msg_send![&*center, removeDeliveredNotification: &*old];
        }
    }
}

/// Shows the notification on a worker thread (the backends block while waiting for a click).
pub fn show(tab: TabId, id: u64, pad_name: &str, title: &str, body: &str, proxy: EventLoopProxy<UserEvent>) {
    let summary = if title.is_empty() { pad_name.to_string() } else { clip(title, 120) };
    let body = format!("{pad_name}: {}", clip(body, 300));
    std::thread::spawn(move || {
        let clicked = move |reply: Option<String>| {
            let _ = proxy.send_event(match reply {
                Some(text) if !text.trim().is_empty() => UserEvent::NotificationReply(tab, id, text),
                _ => UserEvent::NotificationClicked(tab, id),
            });
        };
        if let Err(e) = platform_show(&summary, &body, clicked) {
            eprintln!("webpad: notification failed: {e}");
        }
    });
}

#[cfg(target_os = "macos")]
fn platform_show(summary: &str, body: &str, on_click: impl Fn(Option<String>)) -> Result<(), String> {
    use mac_notification_sys::{MainButton, Notification, NotificationResponse};
    use std::sync::atomic::{AtomicUsize, Ordering};
    static WAITING: AtomicUsize = AtomicUsize::new(0);
    if WAITING.fetch_add(1, Ordering::Relaxed) >= MOST_WAITING {
        drop_oldest();
    }
    let r = Notification::new().title(summary).message(body).main_button(MainButton::Response("Reply")).wait_for_click(true).send();
    WAITING.fetch_sub(1, Ordering::Relaxed);
    match r.map_err(|e| e.to_string())? {
        NotificationResponse::Reply(text) => on_click(Some(text)),
        NotificationResponse::Click | NotificationResponse::ActionButton(_) => on_click(None),
        _ => {}
    }
    Ok(())
}

/// A toast with a reply box. Its events only reach us while WebPad runs, which is when pages can notify.
#[cfg(windows)]
fn platform_show(summary: &str, body: &str, on_click: impl Fn(Option<String>)) -> Result<(), String> {
    use windows::core::{Interface, HSTRING, IInspectable};
    use windows::Data::Xml::Dom::XmlDocument;
    use windows::Foundation::{IReference, TypedEventHandler};
    use windows::UI::Notifications::{ToastActivatedEventArgs, ToastNotification, ToastNotificationManager};
    // shortcut: shown as from PowerShell (a registered app id); register WebPad's own id if the name bothers.
    const APP_ID: &str = "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\WindowsPowerShell\\v1.0\\powershell.exe";
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
    let xml = format!(
        r#"<toast launch="open"><visual><binding template="ToastGeneric"><text>{}</text><text>{}</text></binding></visual><actions><input id="reply" type="text" placeHolderContent="Reply"/><action content="Send" arguments="reply" hint-inputId="reply"/></actions></toast>"#,
        esc(summary),
        esc(body)
    );
    let run = || -> windows::core::Result<(ToastNotification, std::sync::mpsc::Receiver<Option<String>>)> {
        let doc = XmlDocument::new()?;
        doc.LoadXml(&HSTRING::from(xml.as_str()))?;
        let toast = ToastNotification::CreateToastNotification(&doc)?;
        let (tx, rx) = std::sync::mpsc::channel();
        toast.Activated(&TypedEventHandler::new(move |_, insp: windows::core::Ref<IInspectable>| {
            let reply = insp
                .as_ref()
                .and_then(|i| i.cast::<ToastActivatedEventArgs>().ok())
                .and_then(|a| a.UserInput().ok())
                .and_then(|set| set.Lookup(&HSTRING::from("reply")).ok())
                .and_then(|v| v.cast::<IReference<HSTRING>>().ok())
                .and_then(|r| r.Value().ok())
                .map(|h| h.to_string());
            let _ = tx.send(reply);
            Ok(())
        }))?;
        ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_ID))?.Show(&toast)?;
        Ok((toast, rx))
    };
    // `_toast` stays alive (with its handler) while it can still be answered from the notification center.
    let (_toast, rx) = run().map_err(|e| e.to_string())?;
    if let Ok(reply) = rx.recv_timeout(std::time::Duration::from_secs(3600)) {
        on_click(reply);
    }
    Ok(())
}

#[cfg(not(any(windows, target_os = "macos")))]
fn platform_show(summary: &str, body: &str, on_click: impl Fn(Option<String>)) -> Result<(), String> {
    let handle = notify_rust::Notification::new().appname("WebPad").summary(summary).body(body).show().map_err(|e| e.to_string())?;
    handle.wait_for_action(|action| {
        if action != "__closed" {
            on_click(None);
        }
    });
    Ok(())
}

/// macOS attributes notifications to a bundle id; use ours, not the default.
pub fn init() {
    #[cfg(target_os = "macos")]
    let _ = mac_notification_sys::set_application("app.webpad.browser");
}
