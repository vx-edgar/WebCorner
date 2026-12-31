//! Content web views: one per open tab, each pad with its own cookie/storage store.
use crate::platform::MemoryLeft;
use crate::UserEvent;
use drift_core::commands::{self, Command};
use drift_core::layout::Rect;
use drift_core::session::{is_pdf_url, Pad, PadId, Session, TabId, Theme, PDF_PAD};
use drift_core::sync::Place;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use tao::event_loop::EventLoopProxy;
use tao::window::Window;
use wry::{BackgroundThrottlingPolicy, NewWindowResponse, PageLoadEvent, WebView, WebViewBuilder};

pub struct Tabs {
    views: HashMap<TabId, WebView>,
    /// Where each shown view sits in the window (macOS drops arrive in window coordinates).
    rects: HashMap<TabId, Rect>,
    /// Where the visible panes are.
    panes: Vec<Rect>,
    /// When each view was last on screen; other pads' pages are let go after a while unseen.
    seen: HashMap<TabId, std::time::Instant>,
    /// Comms views still loading at full speed while hidden, by when they were built.
    waking: HashMap<TabId, std::time::Instant>,
    /// When each view was built, and its page's memory (MB) once loaded: what a reload brings it back to.
    loads: HashMap<TabId, (std::time::Instant, Option<u64>)>,
    /// Since when the panel has been tucked away.
    tucked: Option<std::time::Instant>,
    /// Tabs whose next view is a page brought back (saved at the last quit, or let go): it starts paused.
    restore: std::collections::HashSet<TabId>,
    /// Brought back and still loading: they return to where the user was in them.
    back: std::collections::HashSet<TabId>,
    /// Views told to use little memory while nobody sees them.
    resting: std::collections::HashSet<TabId>,
    started: bool,
}

/// Unseen this long, a page outside Comms is let go (it reloads when opened).
const IDLE: std::time::Duration = std::time::Duration::from_secs(10 * 60);
/// The panel tucked away this long, the page left in it rests too.
const REST: std::time::Duration = std::time::Duration::from_secs(60);
/// A Comms page this old has loaded: hidden, it may be slowed again like any hidden page.
const LOADED: std::time::Duration = std::time::Duration::from_secs(2 * 60);

/// All pages together may hold this much memory (MB) before grown ones out of sight are loaded afresh.
const BUDGET: u64 = 1024;
/// The chat apps alone can pass BUDGET, so a page is loaded afresh at most this often.
const AGAIN: std::time::Duration = std::time::Duration::from_secs(30 * 60);

/// How long a page may stay unseen: less while the computer runs short of memory (limits from Gunwale, MIT).
fn idle_after(left: MemoryLeft) -> std::time::Duration {
    match left {
        MemoryLeft::Fine => IDLE,
        MemoryLeft::Low => std::time::Duration::from_secs(2 * 60),
        MemoryLeft::VeryLow => std::time::Duration::from_secs(20),
    }
}

/// One page's memory for `overgrown`, in MB.
struct Weight {
    tab: TabId,
    now: u64,
    /// Just after it loaded.
    fresh: Option<u64>,
    /// Out of sight long enough, and nothing in it would be lost by a reload.
    free: bool,
}

/// Over BUDGET, the free page that a reload shrinks most. Only one grown by half and 200 MB counts, so
/// pages that are simply big aren't reloaded over and over for nothing.
fn overgrown(pages: &[Weight]) -> Option<TabId> {
    if pages.iter().map(|p| p.now).sum::<u64>() <= BUDGET {
        return None;
    }
    let grown = |p: &Weight| p.fresh.map_or(0, |f| p.now.saturating_sub(f));
    pages.iter().filter(|p| p.free && grown(p) >= 200 && grown(p) * 2 >= p.fresh.unwrap_or(0)).max_by_key(|p| grown(p)).map(|p| p.tab)
}

/// Per-pad storage. macOS: a WKWebsiteDataStore per pad id. Windows: a WebView2 user-data folder per pad.
pub struct PadContexts {
    dir: PathBuf,
    #[cfg(not(target_os = "macos"))]
    contexts: HashMap<PadId, wry::WebContext>,
}

impl PadContexts {
    pub fn new(data_dir: &Path) -> Self {
        PadContexts {
            dir: data_dir.join("pads"),
            #[cfg(not(target_os = "macos"))]
            contexts: HashMap::new(),
        }
    }

    /// `pad` is the storage id: the pad's, or a Comms account's own.
    fn builder(&mut self, pad: PadId, theme: Theme) -> WebViewBuilder<'_> {
        #[cfg(not(windows))]
        let _ = theme; // macOS pages follow the app appearance
        #[cfg(target_os = "macos")]
        {
            use wry::WebViewBuilderExtDarwin;
            let _ = &self.dir;
            WebViewBuilder::new().with_data_store_identifier(*pad.as_bytes())
        }
        #[cfg(not(target_os = "macos"))]
        {
            let dir = self.dir.join(pad.to_string());
            #[cfg(target_os = "linux")]
            let first = !self.contexts.contains_key(&pad);
            let ctx = self.contexts.entry(pad).or_insert_with(|| wry::WebContext::new(Some(dir)));
            let b = crate::platform::scrollbars(WebViewBuilder::new_with_web_context(ctx));
            // WebKitGTK takes the PDF viewer's scheme once per storage, not per page.
            #[cfg(target_os = "linux")]
            let b = if first { b.with_custom_protocol(crate::pdfview::SCHEME.into(), |_, r| crate::pdfview::handle(r)) } else { b };
            #[cfg(windows)]
            let b = {
                use wry::WebViewBuilderExtWindows;
                b.with_additional_browser_args(crate::platform::BROWSER_ARGS).with_theme(wry_theme(theme))
            };
            b
        }
    }

    /// Delete a removed pad's (or Comms account's) cookies and site data. Call after its views are dropped.
    pub fn remove(&mut self, pad: PadId) {
        #[cfg(target_os = "macos")]
        {
            use wry::WebViewExtDarwin;
            WebView::remove_data_store(pad.as_bytes(), |r| {
                if let Err(e) = r {
                    eprintln!("webpad: could not remove pad data: {e}");
                }
            });
        }
        #[cfg(not(target_os = "macos"))]
        {
            self.contexts.remove(&pad);
            // shortcut: WebView2 may still hold files for a moment; a leftover folder is only disk space.
            let _ = std::fs::remove_dir_all(self.dir.join(pad.to_string()));
        }
    }
}

#[cfg(windows)]
pub fn wry_theme(t: Theme) -> wry::Theme {
    match t {
        Theme::Dark => wry::Theme::Dark,
        Theme::Light => wry::Theme::Light,
        Theme::System => wry::Theme::Auto,
    }
}

pub fn is_pdf(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
}

thread_local! {
    /// Addresses ending in .pdf to open as a page, once: WebPad couldn't fetch a PDF from them.
    static PDF_PAGES: std::cell::RefCell<std::collections::HashSet<String>> = Default::default();
}

pub fn open_as_page(url: &str) {
    PDF_PAGES.with(|m| m.borrow_mut().insert(url.to_string()));
}

/// Loads `url` in the page that asked for it: in its frame, if that is where it was.
pub fn open_page_js(url: &str) -> String {
    let u = serde_json::Value::from(url);
    format!("(() => {{ const f = [...document.querySelectorAll('iframe,embed')].find(f => f.src === {u}); if (f) f.src = {u}; else location.href = {u}; }})()")
}

pub fn pdf_fetch_js(url: &str, name: &str) -> String {
    let q = |s: &str| serde_json::Value::from(s).to_string();
    include_str!("../assets/pdf-fetch.js").replace("__NAME__", &q(name)).replace("__URL__", &q(url))
}

/// PDF files dropped on the tab bar or pad strip open in the PDF pad.
pub fn pdf_drop_handler(proxy: EventLoopProxy<UserEvent>) -> impl Fn(wry::DragDropEvent) -> bool {
    move |e| match e {
        wry::DragDropEvent::Enter { .. } => {
            let _ = proxy.send_event(UserEvent::PagePressed); // an open menu keeps the chrome over the page: close it, so the page gets the drop
            false
        }
        wry::DragDropEvent::Drop { paths, .. } if paths.iter().any(|p| is_pdf(p)) => {
            for p in paths.into_iter().filter(|p| is_pdf(p)) {
                let _ = proxy.send_event(UserEvent::OpenPdf(p, None));
            }
            true
        }
        _ => false,
    }
}

/// Script that makes the page download `url` (a blob: or data: file of its own) under a name from its type.
pub fn save_in_page_js(url: &str) -> String {
    let u = serde_json::Value::from(url);
    format!(
        r#"(async () => {{
  const b = await (await fetch({u})).blob();
  const a = document.createElement("a");
  a.href = URL.createObjectURL(b);
  a.download = "download." + ((b.type.split("/")[1] || "bin").split(/[;+]/)[0]);
  document.body.appendChild(a); a.click(); a.remove();
  setTimeout(() => URL.revokeObjectURL(a.href), 60000);
}})()"#
    )
}

/// Dropped files for `drop_js`: name, type and contents of each. Also the names of those left out for size.
/// shortcut: files go inline as base64, capped at 100 MB a drop; stream them if bigger drops are needed.
pub fn drop_files(paths: &[PathBuf]) -> (Vec<serde_json::Value>, Vec<String>) {
    use base64::Engine;
    let (mut total, mut files, mut too_big) = (0, Vec::new(), Vec::new());
    for p in paths {
        let (Ok(m), Some(name)) = (p.metadata(), p.file_name()) else { continue };
        let name = name.to_string_lossy().into_owned();
        if !m.is_file() {
            continue; // folders are skipped
        }
        if total + m.len() > 100 << 20 {
            too_big.push(name); // before reading it into memory
            continue;
        }
        let Ok(bytes) = std::fs::read(p) else { continue };
        total += m.len();
        let mime = mime_guess::from_path(p).first_raw().unwrap_or("");
        files.push(serde_json::json!([name, mime, base64::engine::general_purpose::STANDARD.encode(bytes)]));
    }
    (files, too_big)
}

/// Script that gives `files` to a page as an HTML drop (dragenter, dragover, drop) at (x, y).
pub fn drop_js(files: Vec<serde_json::Value>, x: i32, y: i32) -> String {
    format!(
        r#"(() => {{
  const dt = new DataTransfer();
  for (const [name, type, b64] of {files}) {{
    const bin = atob(b64), u = new Uint8Array(bin.length);
    for (let i = 0; i < bin.length; i++) u[i] = bin.charCodeAt(i);
    dt.items.add(new File([u], name, {{ type }}));
  }}
  const at = () => document.elementFromPoint({x}, {y}) || document.body;
  const fire = (el, t) => el.dispatchEvent(new DragEvent(t, {{ bubbles: true, cancelable: true, composed: true, dataTransfer: dt, clientX: {x}, clientY: {y} }}));
  const el = at();
  fire(el, "dragenter"); fire(el, "dragover");
  // Pages like WhatsApp show a drop zone on dragenter and take the drop there: let it appear first.
  setTimeout(() => {{
    const z = at(); if (z !== el) {{ fire(z, "dragenter"); fire(z, "dragover"); }}
    if (!fire(z, "drop")) return; // the page took it
    // Nobody took the drop: hand the files over as a paste, which WhatsApp and most chat boxes take.
    const box = document.querySelector('footer [contenteditable="true"]') || (document.activeElement?.isContentEditable || /^(INPUT|TEXTAREA)$/.test(document.activeElement?.tagName) ? document.activeElement : null) || document.body;
    box.focus?.();
    box.dispatchEvent(new ClipboardEvent("paste", {{ bubbles: true, cancelable: true, composed: true, clipboardData: dt }}));
  }}, 200);
}})()"#,
        files = serde_json::Value::from(files)
    )
}

thread_local! {
    /// Downloads WebPad's engine gave back, by URL, and where the web view should save them.
    static VIEW_DOWNLOADS: std::cell::RefCell<HashMap<String, PathBuf>> = Default::default();
}

/// The next web-view download of `url` goes ahead, to `path`, instead of to WebPad's engine.
pub fn let_view_download(url: &str, path: PathBuf) {
    VIEW_DOWNLOADS.with(|m| m.borrow_mut().insert(url.to_string(), path));
}

thread_local! {
    /// The folder downloads were last saved to (Settings' download folder), for files a page makes itself.
    static DOWNLOAD_DIR: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

thread_local! {
    /// Where the web view is saving each of its own downloads, by URL: macOS reports no path when one ends.
    static SAVING: std::cell::RefCell<HashMap<String, PathBuf>> = Default::default();
}

pub fn set_download_dir(dir: Option<PathBuf>) {
    DOWNLOAD_DIR.with(|d| *d.borrow_mut() = dir.filter(|d| d.is_dir()));
}

fn download_target(url: &str, suggested: &Path) -> Option<PathBuf> {
    let dir = DOWNLOAD_DIR.with(|d| d.borrow().clone()).or_else(|| Some(directories::UserDirs::new()?.download_dir()?.to_path_buf()))?;
    Some(drift_core::files::unique_path(&dir, &file_name(url, suggested)))
}

/// A safe file name for a download: the engine's suggestion, else the URL's last part.
fn file_name(url: &str, suggested: &Path) -> String {
    let name = suggested
        .file_name()
        .and_then(|n| n.to_str())
        .map(str::to_string)
        .or_else(|| url.rsplit('/').next().filter(|s| !s.is_empty()).map(|s| s.split('?').next().unwrap_or(s).to_string()))
        .unwrap_or_else(|| "download".into());
    // Never let a server-chosen name step outside Downloads.
    let name = name.replace('\\', "/");
    Path::new(&name).file_name().and_then(|n| n.to_str()).unwrap_or("download").to_string()
}

impl Tabs {
    /// The drop point inside `tab`'s page. wry gives macOS drops in window points, from the window's left
    /// and measured down from the page's own height, so a page below the window's top or right of its
    /// left edge got them off by its offset.
    pub fn page_point(&self, tab: TabId, (x, y): (i32, i32), win_h: i32) -> (i32, i32) {
        match self.rects.get(&tab) {
            Some(r) if cfg!(target_os = "macos") => (x - r.x, y + win_h - r.y - r.h),
            _ => (x, y),
        }
    }

    pub fn new() -> Self {
        Tabs { views: HashMap::new(), rects: HashMap::new(), panes: vec![], seen: HashMap::new(), waking: HashMap::new(), loads: HashMap::new(), tucked: None, restore: Default::default(), back: Default::default(), resting: Default::default(), started: false }
    }

    #[cfg(windows)]
    pub fn all(&self) -> impl Iterator<Item = &WebView> {
        self.views.values()
    }

    pub fn ids(&self) -> Vec<TabId> {
        self.views.keys().copied().collect()
    }

    /// Drop these views; the next sync builds them again.
    pub fn forget(&mut self, tabs: &[TabId]) {
        for t in tabs {
            self.views.remove(t);
            self.rects.remove(t);
            self.waking.remove(t);
            self.loads.remove(t);
            self.resting.remove(t);
            self.restore.insert(*t);
        }
    }

    /// If this tab's page isn't loaded, it starts paused when it is.
    pub fn start_paused(&mut self, tab: TabId) {
        if !self.views.contains_key(&tab) {
            self.restore.insert(tab);
        }
    }

    /// True once for a page that was let go and has now loaded again.
    pub fn came_back(&mut self, tab: TabId) -> bool {
        self.back.remove(&tab)
    }

    /// The panel comes out: the pages in it get their memory back.
    pub fn wake(&mut self, s: &Session) {
        for t in s.pads.iter().find(|p| Some(p.id) == s.selected_pad && !s.home).map(|p| p.panes()).unwrap_or_default() {
            if let (true, Some(v)) = (self.resting.remove(&t), self.views.get(&t)) {
                crate::platform::rest(v, false);
            }
        }
    }

    /// Runs every few seconds: hidden Comms pages that have loaded go back to normal background speed,
    /// and pages of other pads unseen for `idle_after` are let go, unless they play sound or video (`playing`).
    /// The rest of the pages out of sight are told to use little memory; they keep running.
    /// Over BUDGET, the most overgrown page out of sight goes too, one per run; a Comms page then loads
    /// again right away. True when a view was let go.
    pub fn tidy(&mut self, s: &Session, playing: &[TabId], panel_out: bool) -> bool {
        let now = std::time::Instant::now();
        let shown = s.pads.iter().find(|p| Some(p.id) == s.selected_pad && !s.home).map(|p| p.panes()).unwrap_or_default();
        for t in shown.iter().chain(playing) {
            self.seen.insert(*t, now);
        }
        self.waking.retain(|t, born| {
            let done = now.duration_since(*born) >= LOADED;
            if done {
                if let Some(v) = self.views.get(t) {
                    crate::platform::keep_awake(v, false);
                }
            }
            !done
        });
        let idle_after = idle_after(crate::platform::memory_left());
        // A PDF may hold notes and highlights not saved yet.
        let keep: Vec<TabId> = s.pads.iter().filter(|p| p.comms || p.id == PDF_PAD).flat_map(|p| p.tabs.iter().map(|t| t.id)).collect();
        let idle: Vec<TabId> = self.views.keys().filter(|t| !keep.contains(t) && self.seen.get(t).is_none_or(|at| now.duration_since(*at) >= idle_after)).copied().collect();
        self.forget(&idle);

        self.tucked = if panel_out { None } else { self.tucked.or(Some(now)) };
        let tucked = self.tucked.is_some_and(|t| now.duration_since(t) >= idle_after);
        let put_away = self.tucked.is_some_and(|t| now.duration_since(t) >= REST);
        for (t, v) in &self.views {
            let rest = (put_away || !shown.contains(t)) && !self.waking.contains_key(t) && !playing.contains(t);
            if rest != self.resting.contains(t) {
                crate::platform::rest(v, rest);
                if rest { self.resting.insert(*t); } else { self.resting.remove(t); }
            }
        }
        let mut pages = vec![];
        for (t, v) in &self.views {
            let (Some(mb), Some((built, fresh))) = (crate::platform::page_memory(v), self.loads.get_mut(t)) else { continue };
            if fresh.is_none() && now.duration_since(*built) >= LOADED {
                *fresh = Some(mb);
            }
            let unseen = if shown.contains(t) { tucked } else { self.seen.get(t).is_none_or(|at| now.duration_since(*at) >= idle_after) };
            let pdf = s.pads.iter().any(|p| p.id == PDF_PAD && p.tabs.iter().any(|x| x.id == *t));
            pages.push(Weight { tab: *t, now: mb, fresh: *fresh, free: unseen && now.duration_since(*built) >= AGAIN && !pdf && !playing.contains(t) });
        }
        let over = overgrown(&pages);
        if let Some(t) = over {
            let mb = pages.iter().find(|p| p.tab == t).map_or(0, |p| p.now);
            eprintln!("webpad: pages hold {} MB; one of {mb} MB is loaded afresh", pages.iter().map(|p| p.now).sum::<u64>());
            self.forget(&[t]);
        }
        !idle.is_empty() || over.is_some()
    }

    pub fn get(&self, tab: TabId) -> Option<&WebView> {
        self.views.get(&tab)
    }

    pub fn active<'a>(&'a self, s: &Session) -> Option<&'a WebView> {
        s.active_tab().and_then(|(_, t)| self.views.get(&t))
    }

    /// Drop one pad's views so the next sync rebuilds them with its current settings.
    pub fn drop_pad(&mut self, s: &Session, pad: PadId) {
        if let Some(p) = s.pads.iter().find(|p| p.id == pad) {
            for t in &p.tabs {
                self.views.remove(&t.id);
            }
        }
    }

    /// Every pad's selected tab gets a live view (so pads keep running in the background);
    /// only the active one is visible; views of closed tabs are dropped.
    pub fn sync(&mut self, window: &Window, s: &Session, content: Rect, scale: f64, ctx: &mut PadContexts, proxy: &EventLoopProxy<UserEvent>) {
        // Closed and hibernated tabs lose their views (and the memory their pages held).
        if !std::mem::replace(&mut self.started, true) {
            self.restore.extend(s.pads.iter().flat_map(|p| p.tabs.iter().map(|t| t.id)));
        }
        let open: std::collections::HashSet<TabId> = s.pads.iter().flat_map(|p| p.tabs.iter().filter(|t| !t.asleep).map(|t| t.id)).collect();
        self.views.retain(|id, _| open.contains(id));

        // The active pad's panes (one tab, or up to 3 in split view) and where each goes.
        let shown: HashMap<TabId, Rect> = s
            .pads
            .iter()
            .find(|p| Some(p.id) == s.selected_pad && !s.home)
            .map(|p| {
                let panes = p.panes();
                panes.iter().copied().zip(drift_core::layout::split_rects(content, panes.len(), p.split_rows, &p.split_sizes, (drift_core::layout::SPLIT_GAP as f64 * scale).round() as i32)).collect()
            })
            .unwrap_or_default();
        for pad in &s.pads {
            // Comms keeps every messenger running, so unread counts and notifications stay live;
            // other pads load when shown and keep running until tidy lets them go.
            let live: Vec<TabId> = if pad.comms { pad.tabs.iter().filter(|t| !t.asleep).map(|t| t.id).collect() } else { pad.panes().into_iter().filter(|t| shown.contains_key(t)).collect() };
            for sel in live {
            if self.views.contains_key(&sel) {
                continue;
            }
            let Some(tab) = pad.tabs.iter().find(|t| t.id == sel) else { continue };
            let at = shown.get(&sel).copied();
            let back = self.restore.remove(&sel);
            match build_view(window, ctx.builder(tab.account.unwrap_or(pad.id), s.settings.theme), pad, tab.id, &tab.url, at.unwrap_or(content), at.is_some(), back, proxy, &s.settings.page_js()) {
                Ok(v) => {
                    self.views.insert(sel, v);
                    self.resting.remove(&sel);
                    if back {
                        self.back.insert(sel);
                    }
                    self.seen.insert(sel, std::time::Instant::now());
                    self.loads.insert(sel, (std::time::Instant::now(), None));
                    if pad.comms {
                        self.waking.insert(sel, std::time::Instant::now());
                    }
                }
                Err(e) => eprintln!("webpad: could not open tab: {e}"),
            }
            }
        }
        self.panes = shown.values().copied().collect();
        let radius = page_radius(scale);
        for (id, v) in &self.views {
            let at = shown.get(id);
            if let Some(r) = at {
                if self.resting.remove(id) {
                    crate::platform::rest(v, false);
                }
                self.rects.insert(*id, *r);
                let _ = v.set_bounds(crate::units::bounds(*r));
                crate::platform::round_view(v, r.w, r.h, radius);
            }
            let _ = v.set_visible(at.is_some());
        }
    }

    /// A video's fullscreen: only `tab`'s view shows, filling the window.
    pub fn fill(&self, tab: TabId, r: Rect) {
        for (id, v) in &self.views {
            if *id == tab {
                let _ = v.set_bounds(crate::units::bounds(r));
                crate::platform::round_view(v, r.w, r.h, 0);
            }
            let _ = v.set_visible(*id == tab);
        }
    }

    pub fn panes(&self) -> &[Rect] {
        &self.panes
    }
}

/// Pages sit in a rounded card inside the panel: 8 like Windows 11's own, rounder on the Mac.
pub fn page_radius(scale: f64) -> i32 {
    ((if cfg!(target_os = "macos") { 14.0 } else { 8.0 }) * scale).round() as i32
}

/// `{"zoom":1}` from zoom.js: 1 in, -1 out, 0 reset.
/// `{"pageUrl":..}` from fb-messages.js: Facebook moved without a page load. Only Facebook addresses.
fn page_url_message(body: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    let url = v.get("pageUrl")?.as_str()?;
    let u = url::Url::parse(url).ok().filter(|u| u.scheme() == "https" && u.host_str().is_some_and(|h| h == "facebook.com" || h.ends_with(".facebook.com")))?;
    Some(u.to_string())
}

/// `{"place":{..},"acted":true}` from place.js. Web addresses only; none = just that the page was used.
fn place_message(body: &str) -> Option<(Place, bool)> {
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    let mut p: Place = serde_json::from_value(v.get("place")?.clone()).ok()?;
    if !(p.url.starts_with("https://") || p.url.starts_with("http://")) {
        p = Place::default();
    }
    Some((p, v.get("acted")?.as_bool()?))
}

fn zoom_message(body: &str) -> Option<i32> {
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    v.get("zoom")?.as_i64().map(|z| z as i32)
}

/// `{"notPdf":url}` from pdf-fetch.js. Web addresses only.
fn not_pdf_message(body: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    let url = v.get("notPdf")?.as_str()?;
    (url.starts_with("https://") || url.starts_with("http://")).then(|| url.to_string())
}

/// `{"notify":{"title":..,"body":..}}` from notify.js.
fn notify_message(body: &str) -> Option<(u64, String, String)> {
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    let n = v.get("notify")?;
    let s = |k| n.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
    Some((n.get("id").and_then(|x| x.as_u64()).unwrap_or(0), s("title"), s("body")))
}

/// A Comms page's unread breakdown, rebuilt from numbers only (the page's own JSON never reaches the panel).
fn chat_counts(body: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    let c = v.get("chat_counts")?.as_object()?;
    let out: serde_json::Map<String, serde_json::Value> = ["personal", "groups", "communities", "archived"]
        .iter()
        .filter_map(|k| Some((k.to_string(), serde_json::Value::from(c.get(*k)?.as_u64()?.min(100_000)))))
        .collect();
    Some(serde_json::Value::Object(out).to_string())
}

/// paused.js, quiet for the next 20 s.
fn paused_js() -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    include_str!("../assets/paused.js").replace("__UNTIL__", &(now + 20_000).to_string())
}

#[allow(clippy::too_many_arguments)]
fn build_view(
    window: &Window,
    builder: WebViewBuilder<'_>,
    pad: &Pad,
    tab: TabId,
    url: &str,
    content: Rect,
    visible: bool,
    paused: bool,
    proxy: &EventLoopProxy<UserEvent>,
    colors_js: &str,
) -> wry::Result<WebView> {
    let (p_ipc, p_load, p_title, p_new) = (proxy.clone(), proxy.clone(), proxy.clone(), proxy.clone());
    let view_pdf = std::rc::Rc::new(std::cell::Cell::new(false));
    let view_ipc = view_pdf.clone();
    let notify_js = include_str!("../assets/notify.js").replace("__driftNotify__", if pad.notifications { "true" } else { "false" });
    let shields = pad.shields;
    let comms = pad.comms;
    let pad = pad.id;
    let mut builder = builder;
    // macOS: files dropped on a page never reached it (WhatsApp, Claude). Take the drop and hand the
    // files to the page as an HTML drop. Not on Windows: any handler there turns the page's own drops off.
    #[cfg(target_os = "macos")]
    {
        let p = proxy.clone();
        builder = builder.with_drag_drop_handler(move |e| match e {
            wry::DragDropEvent::Drop { paths, position } if !paths.is_empty() => {
                let _ = p.send_event(UserEvent::PageDrop(tab, paths, position));
                true
            }
            _ => false,
        });
    }
    if shields {
        builder = builder.with_initialization_script(include_str!("../assets/fingerprint.js")).with_initialization_script(include_str!("../assets/yt-ads.js"));
    }
    // macOS upgrades every load to https with a WebKit rule list instead (this handler also sees iframes there).
    #[cfg(not(target_os = "macos"))]
    let guard = shields.then(|| std::cell::RefCell::new(drift_core::shields::UpgradeGuard::default()));
    let p_nav = proxy.clone();
    // The page's own address: loading it again (its first load, a reload) isn't a link to a PDF.
    let here = std::rc::Rc::new(std::cell::RefCell::new(url.to_string()));
    let here_load = here.clone();
    builder = builder.with_navigation_handler(move |url| {
        if url.starts_with("magnet:") {
            let _ = p_nav.send_event(UserEvent::DownloadStart { tab, url, name: String::new() });
            return false;
        }
        // shortcut: no fallback to http if https fails; user turns shields off for that pad.
        #[cfg(not(target_os = "macos"))]
        if let Some(u) = guard.as_ref().and_then(|g| g.borrow_mut().decide(&url)) {
            let _ = p_nav.send_event(UserEvent::LoadUrl(tab, u));
            return false;
        }
        if pad == PDF_PAD && (url.starts_with("http://") || url.starts_with("https://")) {
            let _ = p_nav.send_event(UserEvent::NewTab(pad, url)); // a link in a PDF
            return false;
        }
        let bare = |u: &str| u.split('#').next().unwrap_or(u).to_string();
        if is_pdf_url(&url) && bare(&url) != bare(&here.borrow()) && !PDF_PAGES.with(|m| m.borrow_mut().remove(&url)) {
            let _ = p_nav.send_event(UserEvent::FetchPdf(tab, url));
            return false;
        }
        true
    });
    // Comms pages see through to the window's material (glass.js clears their backgrounds).
    let builder = if comms { builder.with_transparent(true).with_initialization_script(include_str!("../assets/glass.js")).with_initialization_script(colors_js) } else { builder };
    // WKWebView's own user agent leaves out Safari's "Version/.. Safari/.." part, so sites such as
    // WhatsApp Web take it for an old browser and ask for Safari 15+.
    // shortcut: fixed Safari version; raise it if a site starts asking for a newer Safari.
    #[cfg(target_os = "macos")]
    let builder = builder.with_user_agent("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.2 Safari/605.1.15");
    // Local PDFs open in the pdf.js viewer with its tools (Windows: Edge's own viewer has them).
    #[cfg(not(windows))]
    let viewer = crate::pdfview::viewer_url(url);
    #[cfg(target_os = "linux")]
    let url = viewer.as_deref().unwrap_or(url);
    #[cfg(target_os = "macos")]
    let (builder, url) = match &viewer {
        Some(v) => (builder.with_custom_protocol(crate::pdfview::SCHEME.into(), |_, r| crate::pdfview::handle(r)), v.as_str()),
        None => (builder, url),
    };
    let view = builder
        .with_url(url)
        .with_bounds(crate::units::bounds(content))
        .with_visible(visible)
        .with_background_throttling(BackgroundThrottlingPolicy::Disabled)
        // macOS: pages can be inspected from Safari's Develop menu, to see why a site misbehaves (Instagram sign-in).
        .with_devtools(cfg!(target_os = "macos"))
        .with_initialization_script(include_str!("../assets/editing.js"))
        .with_initialization_script(if cfg!(target_os = "macos") { include_str!("../assets/keys.js") } else { "" })
        // Windows: WebView2's own Ctrl +/-/0, Ctrl+wheel and pinch zoom. macOS: zoom.js sends keys to us.
        .with_hotkeys_zoom(cfg!(windows))
        .with_initialization_script(if cfg!(target_os = "macos") { include_str!("../assets/zoom.js") } else { "" })
        // In every frame: Meta's sign-in asks for the passkey from inside a frame.
        .with_initialization_script_for_main_only(if cfg!(target_os = "macos") { include_str!("../assets/no-passkeys.js") } else { "" }, false)
        .with_initialization_script_for_main_only(include_str!("../assets/fullscreen.js").replace("__WP_POLY__", if cfg!(target_os = "macos") { "true" } else { "false" }), false)
        .with_initialization_script_for_main_only(if paused { paused_js() } else { String::new() }, false)
        .with_initialization_script(notify_js)
        .with_initialization_script(if pad == PDF_PAD { String::new() } else { include_str!("../assets/place.js").replace("__WP_COMMS__", if comms { "true" } else { "false" }) })
        .with_initialization_script(if comms { include_str!("../assets/chat-counts.js") } else { "" })
        .with_initialization_script(if comms { include_str!("../assets/fb-messages.js") } else { "" })
        .with_initialization_script(if comms { include_str!("../assets/wa-pdf.js") } else { "" })
        .with_ipc_handler(move |req| {
            if let Some(url) = page_url_message(req.body()) {
                let _ = p_ipc.send_event(UserEvent::TabUrl(tab, url));
                return;
            }
            if let Some(on) = match req.body().as_str() { r#"{"fullscreen":true}"# => Some(true), r#"{"fullscreen":false}"# => Some(false), _ => None } {
                let _ = p_ipc.send_event(UserEvent::Fullscreen(tab, on));
                return;
            }
            if let Some((place, acted)) = place_message(req.body()) {
                let _ = p_ipc.send_event(UserEvent::Place(tab, place, acted));
                return;
            }
            if let Some(url) = not_pdf_message(req.body()) {
                let _ = p_ipc.send_event(UserEvent::NotPdf(tab, url));
                return;
            }
            if req.body() == r#"{"viewPdf":1}"# {
                view_ipc.set(true); // the next PDF this page saves opens in a tab, no Save as
                return;
            }
            // Pages may only send the keyboard shortcuts (keys.js on macOS), never other panel commands.
            let key = matches!(
                commands::parse(req.body()),
                Some(Command::SelectTabIndex { .. } | Command::SelectPadIndex { .. } | Command::CloseActiveTab | Command::NewActiveTab | Command::HibernateActiveTab | Command::ReopenClosedTab)
            );
            if key {
                let _ = p_ipc.send_event(UserEvent::Ipc(req.body().clone()));
            } else if req.body() == "{\"pressed\":true}" {
                let _ = p_ipc.send_event(UserEvent::PagePressed);
            } else if let Some(b) = crate::editing_message(req.body()) {
                let _ = p_ipc.send_event(UserEvent::PageEditing(b));
            } else if let Some(dir) = zoom_message(req.body()) {
                let _ = p_ipc.send_event(UserEvent::Zoom(tab, dir));
            } else if let Some((id, title, body)) = notify_message(req.body()) {
                let _ = p_ipc.send_event(UserEvent::Notify { tab, id, title, body });
            } else if let Some(c) = chat_counts(req.body()) {
                let _ = p_ipc.send_event(UserEvent::ChatCounts(tab, c));
            }
        })
        .with_on_page_load_handler(move |ev, url| {
            match ev {
                // A page that navigates away never reports focusout.
                PageLoadEvent::Started => {
                    let _ = p_load.send_event(UserEvent::PageEditing(false));
                    *here_load.borrow_mut() = url;
                }
                PageLoadEvent::Finished => {
                    let url = crate::pdfview::file_url(&url).unwrap_or(url); // the tab keeps the file's own address
                    let _ = p_load.send_event(UserEvent::TabUrl(tab, url));
                    let _ = p_load.send_event(UserEvent::PageLoaded(tab));
                }
            }
        })
        .with_document_title_changed_handler(move |title| {
            let _ = p_title.send_event(UserEvent::TabTitle(tab, title));
        })
        .with_new_window_req_handler(move |url, features| {
            if url.starts_with("blob:") || url.starts_with("data:") {
                // A file made in the page, opened in a new window (some "Download" buttons do this): it
                // can't load anywhere else, so the page itself saves it as a download.
                let _ = p_new.send_event(UserEvent::SaveInPage(tab, url));
                return NewWindowResponse::Deny;
            }
            if features.size.is_some() {
                // shortcut: "sized window.open = popup" heuristic, upgrade if a site's sign-in opens as a tab and breaks.
                // The engine's own popup window keeps the opener link that sign-in flows need.
                // It is made after this returns, so it is raised when this event arrives.
                let _ = p_new.send_event(UserEvent::PopupOpened);
                NewWindowResponse::Allow
            } else {
                let _ = p_new.send_event(UserEvent::NewTab(pad, url));
                NewWindowResponse::Deny
            }
        })
        // No drop handler on pages: on Windows any handler makes wry turn off the page's own file drops
        // (WhatsApp attachments). PDFs dropped on the tab bar or strip still open in a tab.
        .with_download_completed_handler({
            let p = proxy.clone();
            move |url, path, ok| {
                let path = path.or_else(|| SAVING.with(|m| m.borrow_mut().remove(&url))).filter(|p| p.is_file() || !ok);
                // Files the page saved itself (WhatsApp, Telegram media are made in the page): PDFs
                // open in a tab, the rest join WebPad's downloads list so they can be found and opened.
                match path {
                    // A file made in the page goes to main first: it asks where to save it (Save as).
                    Some(path) if ok && is_pdf(&path) && (view_pdf.take() || !(url.starts_with("blob:") || url.starts_with("data:"))) => {
                        let _ = p.send_event(UserEvent::OpenPdf(path, Some(tab)));
                    }
                    Some(path) => {
                        let _ = p.send_event(UserEvent::ViewDownloadDone(url, path, ok));
                    }
                    None => {}
                }
            }
        })
        .with_download_started_handler({
            let p = proxy.clone();
            move |url, path| {
                if let Some(to) = VIEW_DOWNLOADS.with(|m| m.borrow_mut().remove(&url)) {
                    SAVING.with(|m| m.borrow_mut().insert(url.clone(), to.clone()));
                    *path = to; // handed back by WebPad's downloader
                    return true;
                }
                if url.starts_with("http://") || url.starts_with("https://") {
                    let _ = p.send_event(UserEvent::DownloadStart { tab, url: url.clone(), name: file_name(&url, path) });
                    return false;
                }
                // blob: and data: downloads only exist inside the page: the web view saves them.
                match download_target(&url, path) {
                    Some(t) => {
                        SAVING.with(|m| m.borrow_mut().insert(url.clone(), t.clone()));
                        *path = t;
                        true
                    }
                    None => false,
                }
            }
        })
        .build_as_child(window)?;
    crate::platform::attach_shields(&view, shields);
    crate::platform::attach_keys(&view, proxy);
    crate::platform::full_frame_rate(&view);
    if comms {
        crate::platform::keep_awake(&view, true);
    }
    Ok(view)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_dropped_file_too_big_for_a_page_is_named_not_read() {
        let dir = std::env::temp_dir().join(format!("webpad-drop-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let (small, big) = (dir.join("a.txt"), dir.join("film.mp4"));
        std::fs::write(&small, "hi").unwrap();
        std::fs::File::create(&big).unwrap().set_len(1 << 40).unwrap(); // 1 TB on paper: reading it would fail the test
        let (files, too_big) = super::drop_files(&[big, dir.clone(), small]);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!((files.len(), files[0][0].as_str(), too_big), (1, Some("a.txt"), vec!["film.mp4".to_string()]));
    }

    #[test]
    fn overgrown_picks_what_a_reload_shrinks() {
        let id = uuid::Uuid::from_u128;
        let w = |n, now, fresh, free| super::Weight { tab: id(n), now, fresh, free };
        let pick = |p: &[super::Weight]| super::overgrown(p);
        assert_eq!(pick(&[w(1, 700, Some(300), true), w(2, 300, Some(300), true)]), None, "under the budget");
        assert_eq!(pick(&[w(1, 1500, Some(300), true), w(2, 1900, Some(500), true)]), Some(id(2)));
        assert_eq!(pick(&[w(1, 1500, Some(300), true), w(2, 1900, Some(500), false)]), Some(id(1)), "in use, playing or typed in");
        assert_eq!(pick(&[w(1, 1600, Some(1500), true), w(2, 1500, Some(1400), true)]), None, "big, but not grown");
        assert_eq!(pick(&[w(1, 5000, None, true)]), None, "still loading");
    }

    #[test]
    fn pages_go_sooner_when_memory_is_short() {
        use crate::platform::MemoryLeft::{self, *};
        const GB: u64 = 1 << 30;
        // A tenth and a twentieth of what the computer has, counted up to 16 GB.
        assert_eq!(MemoryLeft::of(8 * GB, 16 * GB), Fine);
        assert_eq!(MemoryLeft::of(3 * GB / 2, 16 * GB), Low);
        assert_eq!(MemoryLeft::of(GB / 2, 16 * GB), VeryLow);
        assert_eq!(MemoryLeft::of(2 * GB, 128 * GB), Fine);
        assert_eq!(MemoryLeft::of(0, 0), Fine, "the system didn't say");
        assert_eq!([Fine, Low, VeryLow].map(|m| super::idle_after(m).as_secs()), [600, 120, 20]);
    }

    #[test]
    fn page_url_only_from_facebook() {
        assert_eq!(super::page_url_message(r#"{"pageUrl":"https://www.facebook.com/messages/t/1"}"#).as_deref(), Some("https://www.facebook.com/messages/t/1"));
        assert!(super::page_url_message(r#"{"pageUrl":"https://evil.com/"}"#).is_none());
        assert!(super::page_url_message(r#"{"pageUrl":"javascript:alert(1)"}"#).is_none());
    }

    #[test]
    fn place_message_keeps_only_web_addresses() {
        let (p, acted) = super::place_message(r#"{"place":{"url":"https://x.com/a","y":120,"el":"","t":0,"d":0},"acted":true}"#).unwrap();
        assert!(acted && p.y == 120.0 && p.url == "https://x.com/a");
        assert_eq!(super::place_message(r#"{"place":{"url":"file:///etc/passwd","y":9},"acted":false}"#), Some((Default::default(), false)));
        assert_eq!(super::place_message(r#"{"editing":true}"#), None);
    }

    #[test]
    fn not_pdf_only_web_addresses() {
        assert_eq!(super::not_pdf_message(r#"{"notPdf":"https://x.com/a.pdf"}"#).as_deref(), Some("https://x.com/a.pdf"));
        assert!(super::not_pdf_message(r#"{"notPdf":"javascript:alert(1)"}"#).is_none());
        assert!(super::pdf_fetch_js("https://x.com/a.pdf", "a \"b\".pdf").contains(r#"name = "a \"b\".pdf""#));
    }

    #[test]
    fn drop_js_carries_files() {
        let p = std::env::temp_dir().join("webpad-drop-test.png");
        std::fs::write(&p, b"hi").unwrap();
        let js = super::drop_js(super::drop_files(&[p]).0, 10, 20);
        assert!(js.contains(r#"["webpad-drop-test.png","image/png","aGk="]"#), "{js}");
        assert!(js.contains("elementFromPoint(10, 20)"));
        if let Ok(out) = std::env::var("DROP_JS_OUT") {
            std::fs::write(out, js).unwrap();
        }
    }
}
