use crate::UserEvent;
use block2::RcBlock;
use drift_core::shields::{all_rule_lists, content_blocking_json, https_upgrade_rules_json, EASYLIST, EASYPRIVACY, LISTS_VERSION, rule_list_id};
use objc2::rc::{Retained, Weak};
use objc2::MainThreadMarker;
use objc2_foundation::{NSArray, NSError, NSString};
use objc2_web_kit::{WKContentRuleList, WKContentRuleListStore, WKUserContentController};
use std::cell::RefCell;
use tao::event_loop::{EventLoop, EventLoopProxy, EventLoopWindowTarget};
use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS, EventLoopWindowTargetExtMacOS};
use tao::window::WindowBuilder;
use wry::WebViewExtMacOS;

/// No Dock icon, no menu bar takeover.
pub fn configure_event_loop(el: &mut EventLoop<UserEvent>) {
    el.set_activation_policy(ActivationPolicy::Accessory);
    // App Nap: with its window hidden for a long time, macOS naps WebPad, slowing its timers (the
    // edge watch) and letting its pages be suspended, which left a blank, unresponsive panel after
    // a long idle or sleep (Edgar). Opt out for the app's lifetime; the Mac may still sleep.
    let activity = objc2_foundation::NSProcessInfo::processInfo().beginActivityWithOptions_reason(
        objc2_foundation::NSActivityOptions::UserInitiatedAllowingIdleSystemSleep,
        &NSString::from_str("WebPad watches the screen edge and keeps pages ready"),
    );
    std::mem::forget(activity);
}

pub fn window_builder(b: WindowBuilder) -> WindowBuilder {
    b
}

/// tao's Focused events are reliable on macOS.
pub fn foreground() -> Option<isize> {
    None
}

pub fn hwnd(_window: &tao::window::Window) -> Option<isize> {
    None
}

/// Fades the whole window, pages included.
pub fn set_opacity(window: &tao::window::Window, p: f32) {
    use objc2::msg_send;
    use objc2::runtime::AnyObject;
    use tao::platform::macos::WindowExtMacOS;
    if let Some(w) = unsafe { (window.ns_window() as *const AnyObject).as_ref() } {
        let _: () = unsafe { msg_send![w, setAlphaValue: p as f64] };
    }
}

/// Windows only: the opacity set while hidden holds here.
pub fn cloak(_window: &tao::window::Window, _on: bool) {}

/// Is a mouse button held?
pub fn mouse_down() -> bool {
    let n: usize = unsafe { objc2::msg_send![objc2::class!(NSEvent), pressedMouseButtons] };
    n != 0
}

/// Pop-up windows a site opens (sign-ins) get the normal window level, under the always-on-top panel:
/// lift them above it. They are the engine's own windows, told apart by a bare WKWebView as content.
pub fn raise_popups() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    for w in objc2_app_kit::NSApplication::sharedApplication(mtm).windows() {
        let popup = w.contentView().is_some_and(|v| v.class().name().to_bytes() == b"WKWebView");
        if popup && w.level() < objc2_app_kit::NSModalPanelWindowLevel {
            w.setLevel(objc2_app_kit::NSModalPanelWindowLevel);
            w.orderFrontRegardless();
        }
    }
}

/// The Mac's name from System Settings > General > Sharing.
pub fn device_name() -> String {
    std::process::Command::new("scutil")
        .args(["--get", "ComputerName"])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Mac".into())
}

/// Undo `give_back_focus`: a hidden app's windows can't be shown or focused.
pub fn before_show(target: &EventLoopWindowTarget<UserEvent>) {
    target.show_application();
}

/// After the panel hides: if we still held focus, hand it back to the app the user was in.
pub fn give_back_focus(target: &EventLoopWindowTarget<UserEvent>, had_focus: bool) {
    if had_focus {
        target.hide_application();
    }
}

thread_local! {
    /// Compiled rule lists, as they become ready.
    static RULES: RefCell<Vec<Retained<WKContentRuleList>>> = const { RefCell::new(Vec::new()) };
    /// Content controllers of shields-on views, to receive lists that finish compiling later.
    static CONTROLLERS: RefCell<Vec<Weak<WKUserContentController>>> = const { RefCell::new(Vec::new()) };
}

fn prefix() -> String {
    format!("drift-{LISTS_VERSION}-")
}

fn store() -> Option<Retained<WKContentRuleListStore>> {
    unsafe { WKContentRuleListStore::defaultStore(MainThreadMarker::new()?) }
}

/// Called on the main thread with each finished list.
fn ready(list: *mut WKContentRuleList, err: *mut NSError) {
    let Some(list) = (unsafe { Retained::retain(list) }) else {
        if let Some(e) = unsafe { err.as_ref() } {
            eprintln!("webpad: content rules failed: {}", e.localizedDescription());
        }
        return;
    };
    CONTROLLERS.with(|cs| {
        cs.borrow_mut().retain(|w| match w.load() {
            Some(c) => {
                unsafe { c.addContentRuleList(&list) };
                true
            }
            None => false,
        })
    });
    RULES.with(|r| r.borrow_mut().push(list));
}

fn compile(id: &str, json: &str) {
    let Some(store) = store() else { return };
    let block = RcBlock::new(ready);
    unsafe {
        store.compileContentRuleListForIdentifier_encodedContentRuleList_completionHandler(
            Some(&NSString::from_str(id)),
            Some(&NSString::from_str(json)),
            Some(&block),
        )
    };
}

/// Loads this list version's compiled rules from WebKit's cache, or builds them once (in the background).
pub fn start_shields(proxy: &EventLoopProxy<UserEvent>) {
    let Some(st) = store() else { return };
    let proxy = proxy.clone();
    let block = RcBlock::new(move |ids: *mut NSArray<NSString>| {
        let p = prefix();
        let have: Vec<String> = unsafe { ids.as_ref() }.map(|a| a.iter().map(|s| s.to_string()).collect()).unwrap_or_default();
        let ids = all_rule_lists(&p, &have);
        if ids.is_empty() {
            let proxy = proxy.clone();
            std::thread::spawn(move || {
                let mut chunks = content_blocking_json(&[EASYLIST, EASYPRIVACY]);
                chunks.push(https_upgrade_rules_json());
                let _ = proxy.send_event(UserEvent::ContentRules(chunks));
            });
            return;
        }
        let Some(store) = store() else { return };
        for id in ids {
            let b = RcBlock::new(ready);
            unsafe { store.lookUpContentRuleListForIdentifier_completionHandler(Some(&NSString::from_str(&id)), Some(&b)) };
        }
    });
    unsafe { st.getAvailableContentRuleListIdentifiers(Some(&block)) };
}

/// Compiles freshly built rule JSON (first launch per list version).
pub fn compile_rules(chunks: Vec<String>) {
    let p = prefix();
    for (n, json) in chunks.iter().enumerate() {
        compile(&rule_list_id(&p, n, chunks.len()), json);
    }
}

/// Shields on: the ad/tracker and https-upgrade rule lists. WebKit already blocks third-party cookies.
pub fn attach_shields(view: &wry::WebView, on: bool) {
    if !on {
        return;
    }
    let c = view.manager();
    RULES.with(|r| {
        for list in r.borrow().iter() {
            unsafe { c.addContentRuleList(list) };
        }
    });
    CONTROLLERS.with(|cs| cs.borrow_mut().push(Weak::from_retained(&c)));
}

/// Its model number: two of the same model share it.
pub fn monitor_name(m: &tao::monitor::MonitorHandle) -> String {
    m.name().unwrap_or_default()
}

/// The monitor's rect minus menu bar and Dock, in logical points with a top-left origin like tao's.
pub fn work_area(m: drift_core::layout::Rect) -> drift_core::layout::Rect {
    use objc2_app_kit::NSScreen;
    use objc2_foundation::NSRect;
    let Some(mtm) = MainThreadMarker::new() else { return m };
    let screens = NSScreen::screens(mtm);
    let Some(primary_h) = screens.firstObject().map(|s| s.frame().size.height) else { return m };
    // Cocoa's origin is the primary screen's bottom-left, y up.
    let flip = |r: NSRect| drift_core::layout::Rect {
        x: r.origin.x.round() as i32,
        y: (primary_h - r.origin.y - r.size.height).round() as i32,
        w: r.size.width.round() as i32,
        h: r.size.height.round() as i32,
    };
    let found = screens.iter().find(|s| {
        let f = flip(s.frame());
        (f.x, f.y) == (m.x, m.y)
    });
    found.map_or(m, |s| flip(s.visibleFrame()))
}

/// Start WebPad at login with a LaunchAgent pointing at this binary. Skipped when run from the
/// disk image, so it never points at a /Volumes path that goes away.
pub fn set_open_at_login(on: bool) {
    let (Some(home), Ok(exe)) = (std::env::var_os("HOME"), std::env::current_exe()) else { return };
    let agents = std::path::Path::new(&home).join("Library/LaunchAgents");
    let _ = std::fs::remove_file(agents.join("app.drift.browser.plist")); // the app's old name
    let plist = agents.join("app.webpad.browser.plist");
    if !on {
        let _ = std::fs::remove_file(&plist);
        return;
    }
    let exe = exe.to_string_lossy();
    if exe.starts_with("/Volumes/") {
        return;
    }
    let esc = exe.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let body = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>Label</key><string>app.webpad.browser</string>
<key>ProgramArguments</key><array><string>{esc}</string></array>
<key>RunAtLoad</key><true/>
</dict></plist>
"#
    );
    if let Some(dir) = plist.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(&plist, body);
}

/// macOS lays pages out in points, whatever the screen's scale.
pub fn fix_scale(_view: &wry::WebView, _scale: f64) {}

/// macOS gets the number-key shortcuts from keys.js in each page.
pub fn attach_keys(_view: &wry::WebView, _proxy: &EventLoopProxy<UserEvent>) {}

/// Cmd+C, V, X, A and Z reach a WKWebView only through the app's Edit menu: with no menu, paste and
/// copy do nothing in pages and boxes. The menu bar stays hidden (Accessory app); the shortcuts work.
pub fn edit_menu() {
    use tray_icon::menu::{Menu, PredefinedMenuItem as P, Submenu};
    let edit = Submenu::with_items("Edit", true, &[&P::undo(None), &P::redo(None), &P::separator(), &P::cut(None), &P::copy(None), &P::paste(None), &P::select_all(None)]);
    let app = Submenu::with_items("WebPad", true, &[&P::hide(None), &P::quit(None)]);
    let menu = Menu::new();
    if let (Ok(edit), Ok(app)) = (edit, app) {
        if menu.append_items(&[&app, &edit]).is_ok() {
            menu.init_for_nsapp();
            std::mem::forget(menu); // NSApp keeps using it for the app's whole life
        }
    }
}

/// WebKit holds pages in apps near 60 fps; only Safari turns that off. Turn off the same WebKit
/// feature ("PreferPageRenderingUpdatesNear60FPSEnabled") so pages follow 120 Hz ProMotion screens.
/// shortcut: private WebKit API (fine unsigned, never App Store); if Apple renames it this does nothing.
/// Comms pages run at full speed while hidden. WebKit slows hidden pages (timers throttled, their
/// process napped), and WebPad's panel is hidden most of the time, so WhatsApp, opened hidden at
/// launch, sat almost idle until shown and took minutes to start (seen on Edgar's Mac).
/// shortcut: WebKit's private WKPreferences setters, skipped where missing; recheck after macOS updates.
pub fn keep_awake(view: &wry::WebView, awake: bool) {
    use objc2::runtime::{AnyObject, Bool, Sel};
    use objc2::{msg_send, sel};
    use wry::WebViewExtMacOS;
    let slow = Bool::new(!awake);
    let wv = view.webview();
    unsafe {
        let config: *mut AnyObject = msg_send![&*wv, configuration];
        let prefs: *mut AnyObject = msg_send![config, preferences];
        let Some(prefs) = prefs.as_ref() else { return };
        let has = |s: Sel| -> bool {
            let ok: Bool = msg_send![prefs, respondsToSelector: s];
            ok.as_bool()
        };
        if has(sel!(_setHiddenPageDOMTimerThrottlingEnabled:)) {
            let _: () = msg_send![prefs, _setHiddenPageDOMTimerThrottlingEnabled: slow];
        }
        if has(sel!(_setHiddenPageDOMTimerThrottlingAutoIncreases:)) {
            let _: () = msg_send![prefs, _setHiddenPageDOMTimerThrottlingAutoIncreases: slow];
        }
        if has(sel!(_setPageVisibilityBasedProcessSuppressionEnabled:)) {
            let _: () = msg_send![prefs, _setPageVisibilityBasedProcessSuppressionEnabled: slow];
        }
    }
}

pub fn full_frame_rate(view: &wry::WebView) {
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    use objc2::{msg_send, sel};
    use wry::WebViewExtMacOS;
    let wv = view.webview();
    let Some(cls) = AnyClass::get(c"WKPreferences") else { return };
    unsafe {
        let ok: Bool = msg_send![cls, respondsToSelector: sel!(_features)];
        if !ok.as_bool() {
            return;
        }
        let config: *mut AnyObject = msg_send![&*wv, configuration];
        let prefs: *mut AnyObject = msg_send![config, preferences];
        let Some(prefs) = prefs.as_ref() else { return };
        let ok: Bool = msg_send![prefs, respondsToSelector: sel!(_setEnabled:forFeature:)];
        if !ok.as_bool() {
            return;
        }
        let features: *mut NSArray<AnyObject> = msg_send![cls, _features];
        let Some(features) = features.as_ref() else { return };
        for f in features.iter() {
            let key: *mut NSString = msg_send![&*f, key];
            match key.as_ref().map(|k| k.to_string()).as_deref() {
                Some("PreferPageRenderingUpdatesNear60FPSEnabled") => {
                    let _: () = msg_send![prefs, _setEnabled: Bool::NO, forFeature: &*f];
                }
                // WebKit's own PDF viewer for PDFs inside a page (WhatsApp's file viewer shows "Couldn't
                // open" without it). shortcut: guess from WebKit's feature list, check on a real Mac.
                Some("UnifiedPDFEnabled") => {
                    let _: () = msg_send![prefs, _setEnabled: Bool::YES, forFeature: &*f];
                }
                _ => {}
            }
        }
    }
}

/// WebKit rests hidden pages by itself.
pub fn rest(_view: &wry::WebView, _on: bool) {}

/// macOS's own word for it (what Activity Monitor's memory pressure graph shows).
pub fn memory_left() -> super::MemoryLeft {
    let (mut level, mut size) = (0i32, std::mem::size_of::<i32>());
    unsafe { libc::sysctlbyname(c"kern.memorystatus_vm_pressure_level".as_ptr(), (&raw mut level).cast(), &raw mut size, std::ptr::null_mut(), 0) };
    match level {
        2 => super::MemoryLeft::Low,
        4 => super::MemoryLeft::VeryLow,
        _ => super::MemoryLeft::Fine,
    }
}

/// The memory (MB) of the page's own process, as Activity Monitor counts it.
/// shortcut: WebKit's private process id property; if Apple removes it pages just have no memory limit.
pub fn page_memory(view: &wry::WebView) -> Option<u64> {
    use objc2::runtime::Bool;
    use objc2::{msg_send, sel};
    let wv = view.webview();
    unsafe {
        let ok: Bool = msg_send![&*wv, respondsToSelector: sel!(_webProcessIdentifier)];
        if !ok.as_bool() {
            return None;
        }
        let pid: i32 = msg_send![&*wv, _webProcessIdentifier];
        let mut info: libc::rusage_info_v4 = std::mem::zeroed();
        let got = pid > 0 && libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V4, (&raw mut info).cast()) == 0;
        got.then_some(info.ri_phys_footprint >> 20)
    }
}

/// Clip the whole panel, pages included, to rounded corners.
pub fn round_corners(window: &tao::window::Window, radius: f64) {
    use objc2::msg_send;
    use objc2::runtime::AnyObject;
    use tao::platform::macos::WindowExtMacOS;
    let Some(view) = (unsafe { (window.ns_view() as *const AnyObject).as_ref() }) else { return };
    unsafe {
        let _: () = msg_send![view, setWantsLayer: true];
        let layer: *mut AnyObject = msg_send![view, layer];
        if let Some(layer) = layer.as_ref() {
            let _: () = msg_send![layer, setCornerRadius: radius];
            let _: () = msg_send![layer, setMasksToBounds: true];
        }
    }
    window.set_has_shadow(true);
}

/// A fullscreen video covers the menu bar and the Dock, into the screen's corners.
pub fn cover_screen(window: &tao::window::Window, on: bool) {
    use objc2::{ffi, msg_send, runtime::{AnyClass, Imp, Sel}, sel};
    use objc2_app_kit::{NSFloatingWindowLevel, NSScreen, NSStatusWindowLevel, NSWindow};
    use objc2_foundation::NSRect;
    use tao::platform::macos::WindowExtMacOS;
    // macOS pushes a window that would cover the menu bar down below it, which cut off the video's
    // bottom. AppKit asks the window's class about that; tao's has no answer of its own, so add one.
    extern "C-unwind" fn constrain(w: &NSWindow, _: Sel, frame: NSRect, screen: *mut NSScreen) -> NSRect {
        if w.level() >= NSStatusWindowLevel {
            return frame;
        }
        unsafe { msg_send![super(w, objc2::class!(NSWindow)), constrainFrameRect: frame, toScreen: screen] }
    }
    let Some(w) = (unsafe { (window.ns_window() as *const NSWindow).as_ref() }) else { return };
    let class: *mut AnyClass = unsafe { msg_send![w, class] };
    unsafe {
        let sel = sel!(constrainFrameRect:toScreen:);
        if let Some(m) = objc2::class!(NSWindow).instance_method(sel) {
            let imp: Imp = std::mem::transmute(constrain as extern "C-unwind" fn(_, _, _, _) -> _);
            // Does nothing when the class already has it.
            ffi::class_addMethod(class, sel, imp, ffi::method_getTypeEncoding(m));
        }
    }
    w.setLevel(if on { NSStatusWindowLevel } else { NSFloatingWindowLevel });
    round_corners(window, if on { 0.0 } else { crate::material::RADIUS });
}

/// Clip a page's web view to rounded corners (`radius` in points; the layer keeps it across resizes).
pub fn round_view(view: &wry::WebView, _w: i32, _h: i32, radius: i32) {
    use objc2::msg_send;
    use objc2::runtime::AnyObject;
    use wry::WebViewExtMacOS;
    let wv = view.webview();
    let v = objc2::rc::Retained::as_ptr(&wv).cast::<AnyObject>();
    let Some(v) = (unsafe { v.as_ref() }) else { return };
    unsafe {
        let _: () = msg_send![v, setWantsLayer: true];
        let layer: *mut AnyObject = msg_send![v, layer];
        if let Some(layer) = layer.as_ref() {
            let _: () = msg_send![layer, setCornerRadius: radius as f64];
            let _: () = msg_send![layer, setMasksToBounds: true];
        }
    }
}

/// Stay on screen when `give_back_focus` hides the app after the panel tucks away.
pub fn keep_visible(window: &tao::window::Window) {
    use objc2::msg_send;
    use objc2::runtime::AnyObject;
    use tao::platform::macos::WindowExtMacOS;
    if let Some(w) = unsafe { (window.ns_window() as *const AnyObject).as_ref() } {
        let _: () = unsafe { msg_send![w, setCanHide: false] };
    }
}

/// The system already hides scrollbars when not scrolling (macOS default).
pub fn scrollbars(b: wry::WebViewBuilder<'_>) -> wry::WebViewBuilder<'_> {
    b
}

/// See `App::float_menu`. The mask is two layers: everything but the panes, and the menu.
pub fn float_chrome(chrome: &wry::WebView, cut: Option<super::Cut>) {
    use objc2_app_kit::NSView;
    use objc2_core_foundation::{CGPoint, CGRect, CGSize};
    use objc2_core_graphics::CGMutablePath;
    use objc2_quartz_core::{kCAFillRuleEvenOdd, CALayer, CAShapeLayer, CATransaction};
    let wv = chrome.webview();
    let view: &NSView = &wv;
    view.setWantsLayer(true);
    let Some(layer) = view.layer() else { return };
    CATransaction::begin();
    CATransaction::setDisableActions(true); // no fading between the two
    match &cut {
        None => unsafe { layer.setMask(None) },
        Some(c) => {
            // From the view's coordinates (top-left origin, like the panes') to its layer's.
            let rect = |x: i32, y: i32, w: i32, h: i32| view.convertRectToLayer(CGRect::new(CGPoint::new(x as f64, y as f64), CGSize::new(w as f64, h as f64)));
            let shape = |path: &CGMutablePath| {
                let s = CAShapeLayer::new();
                s.setPath(Some(path));
                s.setFillRule(unsafe { kCAFillRuleEvenOdd });
                s
            };
            // Corners can't be rounder than half a side.
            let rounded = |path: &CGMutablePath, r: &drift_core::layout::Rect, radius: i32| {
                let k = radius.min(r.w / 2).min(r.h / 2).max(0) as f64;
                unsafe { CGMutablePath::add_rounded_rect(Some(path), std::ptr::null(), rect(r.x, r.y, r.w, r.h), k, k) };
            };
            let around = CGMutablePath::new();
            unsafe { CGMutablePath::add_rect(Some(&around), std::ptr::null(), rect(0, 0, c.size.0, c.size.1)) };
            c.panes.iter().for_each(|p| rounded(&around, p, c.pane_radius));
            let menu = CGMutablePath::new();
            rounded(&menu, &c.menu, c.menu_radius);
            let mask = CALayer::new();
            mask.setFrame(layer.bounds());
            mask.addSublayer(&shape(&around));
            mask.addSublayer(&shape(&menu));
            unsafe { layer.setMask(Some(&mask)) };
        }
    }
    CATransaction::commit();
    // Above or below the pages. Setting the same subviews in a new order moves them without taking them out.
    let Some(parent) = (unsafe { view.superview() }) else { return };
    let mut views = parent.subviews().to_vec();
    let Some(i) = views.iter().position(|v| std::ptr::eq(&**v, view)) else { return };
    let me = views.remove(i);
    // Below the pages is still above the window's material, which is a plain view.
    let lowest = views.iter().position(|v| v.downcast_ref::<objc2_web_kit::WKWebView>().is_some());
    let to = if cut.is_some() { views.len() } else { lowest.unwrap_or(views.len()) };
    if i != to {
        views.insert(to, me);
        let focus = view.window().and_then(|w| w.firstResponder());
        parent.setSubviews(&NSArray::from_retained_slice(&views));
        if let (Some(w), Some(f)) = (view.window(), focus) {
            if w.firstResponder().as_deref() != Some(&*f) {
                w.makeFirstResponder(Some(&f));
            }
        }
    }
}

/// Opens a web address in the default browser.
pub fn open_in_browser(url: &str) {
    if let Err(e) = std::process::Command::new("open").arg(url).spawn() {
        eprintln!("webpad: could not open the default browser: {e}");
    }
}
