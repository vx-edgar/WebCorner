use crate::UserEvent;
use drift_core::shields::Shields;
use std::rc::Rc;
use tao::event_loop::{EventLoop, EventLoopProxy, EventLoopWindowTarget};
use tao::platform::windows::WindowBuilderExtWindows;
use tao::window::WindowBuilder;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::{take_pwstr, WebResourceRequestedEventHandler};
use windows::core::{Interface, PWSTR, w};
use wry::WebViewExtWindows;

/// wry's defaults plus blocking third-party cookies, and without Edge's extras and the empty page process the
/// engine keeps ready: each pad's engine had its own. One --disable-features only: a second replaces the first.
pub const BROWSER_ARGS: &str =
    "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,SpareRendererForSitePerProcess,msEdgeTranslate,Translate,msShoppingTrigger,msEdgeCollections,msEdgeSidebarV2,msEdgeDiscover,OptimizationHints,MediaRouter --test-third-party-cookie-phaseout";

pub fn configure_event_loop(_el: &mut EventLoop<UserEvent>) {}

pub fn window_builder(b: WindowBuilder) -> WindowBuilder {
    // Windows leaves a window that paints nothing solid white, which hides the Acrylic. GDI's black is see-through.
    b.with_skip_taskbar(true).with_background_color((0, 0, 0, 0))
}

/// Windows swaps Acrylic for flat grey once another app is clicked, which for a pinned panel is most of the
/// time. So the window always tells it that it's the active one; that changes nothing else, it has no title bar.
pub fn keep_glass(window: &tao::window::Window) {
    use tao::platform::windows::WindowExtWindows;
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
    use windows::Win32::UI::WindowsAndMessaging::WM_NCACTIVATE;
    unsafe extern "system" fn active(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _: usize, _: usize) -> LRESULT {
        unsafe { DefSubclassProc(hwnd, msg, if msg == WM_NCACTIVATE { WPARAM(1) } else { wp }, lp) }
    }
    let _ = unsafe { SetWindowSubclass(HWND(window.hwnd() as *mut _), Some(active), 1, 0) };
}

/// The foreground top-level window. Used instead of tao's Focused events, which fire `false`
/// whenever focus moves into a page's WebView2 child window.
pub fn foreground() -> Option<isize> {
    let h = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
    Some(h.0 as isize)
}

pub fn hwnd(window: &tao::window::Window) -> Option<isize> {
    use tao::platform::windows::WindowExtWindows;
    Some(window.hwnd())
}

pub fn before_show(_target: &EventLoopWindowTarget<UserEvent>) {}

/// Fades the whole window, pages included. Only a window that is partly see-through is layered, so
/// once it's fully shown nothing differs from a panel that never fades.
pub fn set_opacity(window: &tao::window::Window, p: f32) {
    use tao::platform::windows::WindowExtWindows;
    use windows::Win32::Foundation::{COLORREF, HWND};
    use windows::Win32::Graphics::Gdi::{RedrawWindow, RDW_ALLCHILDREN, RDW_FRAME, RDW_INVALIDATE};
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowLongW, SetLayeredWindowAttributes, SetWindowLongW, GWL_EXSTYLE, LWA_ALPHA, WS_EX_LAYERED};
    let hwnd = HWND(window.hwnd() as *mut _);
    let layered = WS_EX_LAYERED.0 as i32;
    unsafe {
        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE); // tao rewrites it when showing and hiding
        if p < 1.0 {
            if ex & layered == 0 {
                SetWindowLongW(hwnd, GWL_EXSTYLE, ex | layered);
            }
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), (p * 255.0).round() as u8, LWA_ALPHA);
        } else if ex & layered != 0 {
            SetWindowLongW(hwnd, GWL_EXSTYLE, ex & !layered);
            let _ = RedrawWindow(Some(hwnd), None, None, RDW_INVALIDATE | RDW_FRAME | RDW_ALLCHILDREN);
        }
    }
}

/// Keep a shown window off the screen for a moment.
pub fn cloak(window: &tao::window::Window, on: bool) {
    use tao::platform::windows::WindowExtWindows;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_CLOAK};
    let on = on as i32; // BOOL
    let _ = unsafe { DwmSetWindowAttribute(HWND(window.hwnd() as *mut _), DWMWA_CLOAK, std::ptr::from_ref(&on).cast::<core::ffi::c_void>(), 4) };
}

/// Is a mouse button held? Either one, as left and right can be swapped.
pub fn mouse_down() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
    unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0 || GetAsyncKeyState(VK_RBUTTON.0 as i32) < 0 }
}

/// macOS only: there a site's pop-up opens under the panel.
pub fn raise_popups() {}

/// Hiding the window already moves focus to the next window on Windows.
pub fn give_back_focus(_target: &EventLoopWindowTarget<UserEvent>, _had_focus: bool) {}

pub fn start_shields(_proxy: &EventLoopProxy<UserEvent>) {}

pub fn compile_rules(_chunks: Vec<String>) {}

thread_local! {
    static SHIELDS: Rc<Shields> = Rc::new(Shields::bundled());
}

fn request_type(c: COREWEBVIEW2_WEB_RESOURCE_CONTEXT) -> &'static str {
    match c {
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT => "document",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET => "stylesheet",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE => "image",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA => "media",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT => "font",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT => "script",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST | COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH => "xmlhttprequest",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_WEBSOCKET => "websocket",
        _ => "other",
    }
}

/// Strict tracking prevention always; ad/tracker blocking when shields are on.
pub fn attach_shields(view: &wry::WebView, on: bool) {
    let wv = view.webview();
    let env = view.environment();
    unsafe {
        if let Ok(p3) = wv.cast::<ICoreWebView2_13>().and_then(|w| w.Profile()).and_then(|p| p.cast::<ICoreWebView2Profile3>()) {
            let _ = p3.SetPreferredTrackingPreventionLevel(COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_STRICT);
        }
        if !on {
            return;
        }
        let filtered = match wv.cast::<ICoreWebView2_22>() {
            // Covers iframes and workers too.
            Ok(w22) => w22.AddWebResourceRequestedFilterWithRequestSourceKinds(
                w!("*"),
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
            ),
            Err(_) => wv.AddWebResourceRequestedFilter(w!("*"), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL),
        };
        if let Err(e) = filtered {
            eprintln!("webpad: request filter failed: {e}");
            return;
        }
        let shields = SHIELDS.with(Rc::clone);
        let handler = WebResourceRequestedEventHandler::create(Box::new(move |sender, args| {
            let Some(args) = args else { return Ok(()) };
            let mut uri = PWSTR::null();
            args.Request()?.Uri(&mut uri)?;
            let uri = take_pwstr(uri);
            let mut ctx = COREWEBVIEW2_WEB_RESOURCE_CONTEXT::default();
            args.ResourceContext(&mut ctx)?;
            let source = sender
                .and_then(|s| {
                    let mut p = PWSTR::null();
                    s.Source(&mut p).ok()?;
                    Some(take_pwstr(p))
                })
                .unwrap_or_default();
            if shields.should_block(&uri, &source, request_type(ctx)) {
                let resp = env.CreateWebResourceResponse(None, 403, w!("Blocked"), w!(""))?;
                args.SetResponse(&resp)?;
            }
            Ok(())
        }));
        let mut token = 0i64;
        if let Err(e) = wv.add_WebResourceRequested(&handler, &mut token) {
            eprintln!("webpad: request blocking failed: {e}");
        }
    }
}

/// The device path of the monitor plugged in there; Windows can renumber `DISPLAY2` when a dock is reconnected.
pub fn monitor_name(m: &tao::monitor::MonitorHandle) -> String {
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::Graphics::Gdi::{EnumDisplayDevicesW, DISPLAY_DEVICEW};
    const EDD_GET_DEVICE_INTERFACE_NAME: u32 = 1; // lives in WindowsAndMessaging, not with the function
    let output = m.name().unwrap_or_default();
    let mut dd = DISPLAY_DEVICEW { cb: std::mem::size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
    let ok = unsafe { EnumDisplayDevicesW(PCWSTR(HSTRING::from(&output).as_ptr()), 0, &mut dd, EDD_GET_DEVICE_INTERFACE_NAME) }.as_bool();
    let len = dd.DeviceID.iter().position(|&c| c == 0).unwrap_or(dd.DeviceID.len());
    if ok && len > 0 { String::from_utf16_lossy(&dd.DeviceID[..len]) } else { output }
}

/// The monitor's rect minus the taskbar, in physical pixels.
pub fn work_area(m: drift_core::layout::Rect) -> drift_core::layout::Rect {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONULL};
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    let ok = unsafe {
        let h = MonitorFromPoint(POINT { x: m.x + m.w / 2, y: m.y + m.h / 2 }, MONITOR_DEFAULTTONULL);
        !h.is_invalid() && GetMonitorInfoW(h, &mut mi).as_bool()
    };
    if !ok {
        return m;
    }
    let r = mi.rcWork;
    drift_core::layout::Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top }
}

/// Out of sight, a page is asked to use little memory. It keeps running, so messages still arrive.
/// Not TrySuspend: that stops the page's scripts, and with them its notifications and unfinished answers.
pub fn rest(view: &wry::WebView, on: bool) {
    use wry::MemoryUsageLevel::{Low, Normal};
    if let Err(e) = view.set_memory_usage_level(if on { Low } else { Normal }) {
        eprintln!("webpad: memory level not set: {e}");
    }
}

pub fn memory_left() -> super::MemoryLeft {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut m = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    if unsafe { GlobalMemoryStatusEx(&mut m) }.is_err() {
        return super::MemoryLeft::Fine;
    }
    super::MemoryLeft::of(m.ullAvailPhys.min(m.ullAvailPageFile), m.ullTotalPhys)
}

thread_local! {
    /// Each page's last known memory (MB), by its engine's process and its main frame there.
    static PAGE_MB: std::cell::RefCell<std::collections::HashMap<(u32, u32), u64>> = Default::default();
}

/// The memory (MB) only this page's processes hold. The engine answers later, so this is what it said the
/// last time (a few seconds ago); none yet the first time.
pub fn page_memory(view: &wry::WebView) -> Option<u64> {
    let (mut engine, mut page) = (0, 0);
    unsafe {
        let wv = view.webview();
        wv.BrowserProcessId(&mut engine).ok()?;
        wv.cast::<ICoreWebView2_20>().ok()?.FrameId(&mut page).ok()?;
        let env = view.environment().cast::<ICoreWebView2Environment13>().ok()?;
        env.GetProcessExtendedInfos(&webview2_com::GetProcessExtendedInfosCompletedHandler::create(Box::new(move |r, all| {
            let mb = r.ok().and(all).and_then(|all| page_mb(&all, page));
            PAGE_MB.with(|m| match mb {
                Some(mb) => m.borrow_mut().insert((engine, page), mb),
                None => m.borrow_mut().remove(&(engine, page)),
            });
            Ok(())
        })))
        .ok()?;
    }
    PAGE_MB.with(|m| m.borrow().get(&(engine, page)).copied())
}

/// The page processes that draw `page` or its frames. One shared with other pages counts for its share.
fn page_mb(all: &ICoreWebView2ProcessExtendedInfoCollection, page: u32) -> Option<u64> {
    let mut total = None;
    unsafe {
        let mut count = 0;
        all.Count(&mut count).ok()?;
        for i in 0..count {
            let Ok(p) = all.GetValueAtIndex(i) else { continue };
            let Ok(info) = p.ProcessInfo() else { continue };
            let (mut kind, mut pid) = (COREWEBVIEW2_PROCESS_KIND::default(), 0);
            if info.Kind(&mut kind).is_err() || kind != COREWEBVIEW2_PROCESS_KIND_RENDERER || info.ProcessId(&mut pid).is_err() {
                continue;
            }
            let pages = pages_of(&p);
            if pages.contains(&page) {
                *total.get_or_insert(0) += private_mb(pid as u32).unwrap_or(0) / pages.len() as u64;
            }
        }
    }
    total
}

/// The main frames of the pages a process draws.
fn pages_of(p: &ICoreWebView2ProcessExtendedInfo) -> std::collections::HashSet<u32> {
    let mut found = std::collections::HashSet::new();
    unsafe {
        // The iterator doesn't keep the list alive: dropping `list` early crashes (Gunwale saw it with WebView2 158).
        let Ok(list) = p.AssociatedFrameInfos() else { return found };
        let Ok(frames) = list.GetIterator() else { return found };
        let mut more = windows::core::BOOL(0);
        while frames.HasCurrent(&mut more).is_ok() && more.as_bool() {
            if let Some(mut f) = frames.GetCurrent().ok().and_then(|f| f.cast::<ICoreWebView2FrameInfo2>().ok()) {
                while let Some(up) = f.ParentFrameInfo().ok().and_then(|u| u.cast().ok()) {
                    f = up;
                }
                let mut id = 0;
                if f.FrameId(&mut id).is_ok() {
                    found.insert(id);
                }
            }
            if frames.MoveNext(&mut more).is_err() {
                break;
            }
        }
        drop((frames, list));
    }
    found
}

/// What a process alone holds (its private bytes), in MB.
fn private_mb(pid: u32) -> Option<u64> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    let mut c = PROCESS_MEMORY_COUNTERS_EX::default();
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let got = K32GetProcessMemoryInfo(h, (&raw mut c).cast(), std::mem::size_of_val(&c) as u32);
        let _ = CloseHandle(h);
        got.as_bool().then_some(c.PrivateUsage as u64 >> 20)
    }
}

/// WebPad's own pages at exactly the screen's scale, which the window's layout is computed with. Left to itself,
/// WebView2 multiplies in Windows' "Text size" too, so the bars would outgrow their room. Sites keep following it.
pub fn fix_scale(view: &wry::WebView, scale: f64) {
    use wry::WebViewExtWindows;
    if let Ok(c) = view.controller().cast::<ICoreWebView2Controller3>() {
        let _ = unsafe { c.SetShouldDetectMonitorScaleChanges(false).and_then(|()| c.SetRasterizationScale(scale)) };
    }
}

/// Start WebPad when the user signs in: a value under HKCU\...\Run pointing at this exe.
pub fn set_open_at_login(on: bool) {
    use windows::Win32::System::Registry::*;
    let mut key = HKEY::default();
    let run = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, run, None, KEY_SET_VALUE, &mut key).is_err() {
            return;
        }
        let _ = RegDeleteValueW(key, w!("Drift")); // the app's old name
        if on {
            if let Ok(exe) = std::env::current_exe() {
                let cmd: Vec<u16> = format!("\"{}\"", exe.display()).encode_utf16().chain([0]).collect();
                let bytes = std::slice::from_raw_parts(cmd.as_ptr().cast::<u8>(), cmd.len() * 2);
                let _ = RegSetValueExW(key, w!("WebPad"), None, REG_SZ, Some(bytes));
            }
        } else {
            let _ = RegDeleteValueW(key, w!("WebPad"));
        }
        let _ = RegCloseKey(key);
    }
}

/// WebPad's shortcuts (Ctrl/Alt+1..9, Ctrl+T, Ctrl+W), caught by WebView2 before the page sees them: works
/// while a page is loading, in the PDF viewer and on pages that swallow keys.
pub fn device_name() -> String {
    std::env::var("COMPUTERNAME").unwrap_or_else(|_| "Windows PC".into())
}

/// WebView2 already follows the screen's refresh rate.
pub fn full_frame_rate(_view: &wry::WebView) {}
pub fn keep_awake(_view: &wry::WebView, _awake: bool) {}

/// WebView2 handles Ctrl+C/V itself.
pub fn edit_menu() {}

pub fn attach_keys(view: &wry::WebView, proxy: &EventLoopProxy<UserEvent>) {
    use webview2_com::AcceleratorKeyPressedEventHandler;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VIRTUAL_KEY, VK_CONTROL, VK_MENU, VK_SHIFT};
    let p = proxy.clone();
    let handler = AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
        let Some(args) = args else { return Ok(()) };
        let mut kind = COREWEBVIEW2_KEY_EVENT_KIND::default();
        unsafe { args.KeyEventKind(&mut kind)? };
        if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN && kind != COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN {
            return Ok(());
        }
        let mut vk = 0u32;
        unsafe { args.VirtualKey(&mut vk)? };
        let down = |k: VIRTUAL_KEY| unsafe { GetKeyState(k.0 as i32) } < 0;
        // Virtual keys for digits and letters are their ASCII codes.
        let key = char::from_u32(vk).filter(char::is_ascii_alphanumeric).unwrap_or('\0');
        let Some(cmd) = drift_core::commands::shortcut(key, down(VK_CONTROL), down(VK_MENU), down(VK_SHIFT)) else {
            return Ok(());
        };
        // Ctrl+Z still reaches the page (its undo); the app reopens a tab only when nothing is being typed.
        if !(key == 'Z' && !down(VK_SHIFT)) {
            unsafe { args.SetHandled(true)? };
        }
        let _ = p.send_event(UserEvent::Ipc(cmd));
        Ok(())
    }));
    let mut token = 0i64;
    if let Err(e) = unsafe { view.controller().add_AcceleratorKeyPressed(&handler, &mut token) } {
        eprintln!("webpad: shortcut keys unavailable: {e}");
    }
}

/// Windows 11 rounds the window, pages included (DWM clips child windows too). Windows 10 stays square.
pub fn round_corners(window: &tao::window::Window, radius: f64) {
    use tao::platform::windows::WindowExtWindows;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DWMWCP_ROUND};
    let pref = if radius > 0.0 { DWMWCP_ROUND } else { DWMWCP_DONOTROUND };
    let _ = unsafe {
        DwmSetWindowAttribute(HWND(window.hwnd() as *mut _), DWMWA_WINDOW_CORNER_PREFERENCE, std::ptr::from_ref(&pref).cast::<core::ffi::c_void>(), std::mem::size_of_val(&pref) as u32)
    };
}

/// A fullscreen video reaches into the screen's corners; the taskbar already stays under it.
pub fn cover_screen(window: &tao::window::Window, on: bool) {
    round_corners(window, if on { 0.0 } else { crate::material::RADIUS });
}

/// Clip a page's web view to rounded corners. `w`/`h`/`radius` in physical pixels; redo after each resize.
/// shortcut: a window region has no anti-aliasing, so the curve is slightly jagged; a DirectComposition
/// clip would smooth it if that shows.
pub fn round_view(view: &wry::WebView, w: i32, h: i32, radius: i32) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Gdi::{CreateRoundRectRgn, SetWindowRgn};
    use wry::WebViewExtWindows;
    let hwnd = HWND(view.hwnd().0);
    unsafe {
        let rgn = CreateRoundRectRgn(0, 0, w + 1, h + 1, radius * 2, radius * 2);
        let _ = SetWindowRgn(hwnd, Some(rgn), true); // the system owns the region from here
    }
}

/// Nothing to do: Windows only hides what we hide.
pub fn keep_visible(_window: &tao::window::Window) {}

/// Thin scrollbars that fade out when not scrolling, in every view (they share one engine setup, so all must match).
pub fn scrollbars(b: wry::WebViewBuilder<'_>) -> wry::WebViewBuilder<'_> {
    use wry::WebViewBuilderExtWindows;
    b.with_scroll_bar_style(wry::ScrollBarStyle::FluentOverlay)
}

/// See `App::float_menu`.
pub fn float_chrome(chrome: &wry::WebView, cut: Option<super::Cut>) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Gdi::{CombineRgn, CreateRectRgn, CreateRoundRectRgn, DeleteObject, SetWindowRgn, RGN_DIFF, RGN_OR};
    use windows::Win32::UI::WindowsAndMessaging::{SetWindowPos, HWND_BOTTOM, HWND_TOP, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE};
    let hwnd = HWND(chrome.hwnd().0);
    let place = |after| unsafe {
        let _ = SetWindowPos(hwnd, Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    };
    let Some(c) = cut else {
        place(HWND_BOTTOM);
        unsafe { SetWindowRgn(hwnd, None, true) };
        return;
    };
    unsafe {
        let all = CreateRectRgn(0, 0, c.size.0, c.size.1);
        let with = |r: &drift_core::layout::Rect, radius: i32, how| {
            let part = CreateRoundRectRgn(r.x, r.y, r.x + r.w + 1, r.y + r.h + 1, radius * 2, radius * 2);
            CombineRgn(Some(all), Some(all), Some(part), how);
            let _ = DeleteObject(part.into());
        };
        c.panes.iter().for_each(|p| with(p, c.pane_radius, RGN_DIFF));
        with(&c.menu, c.menu_radius, RGN_OR);
        SetWindowRgn(hwnd, Some(all), true); // the system owns the region from here
    }
    place(HWND_TOP);
}

/// Opens a web address in the default browser. Not through explorer.exe: it opens a folder instead for some addresses.
pub fn open_in_browser(url: &str) {
    use windows::core::{w, HSTRING};
    use windows::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    let r = unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(url), None, None, SW_SHOWNORMAL) };
    if r.0 as isize <= 32 {
        eprintln!("webpad: could not open the default browser: {}", r.0 as isize);
    }
}
