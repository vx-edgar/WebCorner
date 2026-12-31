//! WebPad: a browser panel that hides off a screen edge and slides in when the pointer touches it.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod downloads;
mod pdfview;
mod material;
mod notify;
mod platform;
mod tabs;
mod tray;
mod updates;
mod torrents;
mod units;
mod videos;
mod widget;

use drift_core::commands::{self, Command};
use drift_core::download::Status;
use drift_core::layout::{self, layout, Monitor, Rect};
use drift_core::reveal::{self, panel_pos, Inputs, Phase, Reveal};
use drift_core::session::{self, MonitorId, Session, TabId, PadId};
use drift_core::sync::{Device, Place};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

/// How a view answered a script (page check): 0 not yet, 1 fine, 2 with an error.
type Answered = Arc<AtomicU8>;
/// When the views were asked to answer, and the answers: the panel, then each tab.
type Probe = (Instant, Answered, Vec<(TabId, Answered)>);
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy, EventLoopWindowTarget};
use tao::window::{ResizeDirection, Window, WindowBuilder, WindowId};
use wry::{WebView, WebViewBuilder};

#[derive(Debug)]
pub enum UserEvent {
    Ipc(String),
    PageEditing(bool),
    /// A mouse press on a page.
    PagePressed,
    TabUrl(TabId, String),
    TabTitle(TabId, String),
    /// Where the user is on a page; `true` = they just did something there.
    Place(TabId, Place, bool),
    /// Load this tab's page again at its saved address (it holds nothing unsent).
    Rebuild(TabId),
    /// A Comms page's unread chats by kind, as JSON of numbers.
    ChatCounts(TabId, String),
    NewTab(PadId, String),
    /// A site opened a pop-up window (sign-in): keep it above the panel.
    PopupOpened,
    /// A page's video went fullscreen (true) or came back (false).
    Fullscreen(TabId, bool),
    /// Files dropped on a page (macOS): tab, paths, point in the page.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    PageDrop(TabId, Vec<std::path::PathBuf>, (i32, i32)),
    /// `id` is the page's own number for the notification, to hand its click back to the page.
    Notify { tab: TabId, id: u64, title: String, body: String },
    NotificationClicked(TabId, u64),
    /// Text typed into a notification's reply box.
    NotificationReply(TabId, u64, String),
    LoadUrl(TabId, String),
    /// A page started a download; WebPad's own downloader takes it. `name` is the file name to suggest.
    DownloadStart { tab: TabId, url: String, name: String },
    /// A download stopped (done, paused or failed); `true` = give it back to the web view.
    DownloadEnded(drift_core::download::DownloadId, bool),
    /// A local PDF to read in the PDF pad, and the tab it was opened from.
    OpenPdf(PathBuf, Option<TabId>),
    /// A page went to a PDF on the web: get it, for the PDF pad.
    FetchPdf(TabId, String),
    /// What looked like a PDF couldn't be fetched as one: open it as a page.
    NotPdf(TabId, String),
    /// A page finished loading: it may be a PDF whose address doesn't say so.
    PageLoaded(TabId),
    /// The page is a PDF shown by the engine, at this address; `true` = it has a page to go back to.
    PdfPage(TabId, String, bool),
    /// A page asked to open its own blob:/data: file in a new window: save it instead.
    SaveInPage(TabId, String),
    /// A download the web view saved itself finished (or failed): url, file, ok.
    ViewDownloadDone(String, PathBuf, bool),
    /// macOS page zoom keys: 1 in, -1 out, 0 reset.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Zoom(TabId, i32),
    /// yt-dlp's answer for a page: the title and qualities, or an error (JSON for chrome.html).
    VideoFormats(String),
    /// A video download stopped (done, paused or failed).
    VideoEnded,
    /// Something the user asked for didn't work: its name and why, for the downloads list.
    Failed(String, String),
    /// macOS: content-blocker JSON built off the main thread, ready to compile.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    ContentRules(Vec<String>),
    /// A click on the tray / menu-bar icon's menu.
    Tray(tray::TrayAction),
    /// A newer WebPad: its version and installer URL.
    UpdateFound(String, String),
    /// The update is downloaded and its installer waits for WebPad to quit.
    UpdateReady,
    /// A check the user asked for found nothing newer (None) or failed (the error).
    UpdateChecked(Option<String>),
    UpdateFailed(String),
}

/// True in a page where typed text is still waiting to be sent (editing.js notes the field).
const TYPED_JS: &str = "(window.__wpTyped?.isConnected && !!(window.__wpTyped.value ?? window.__wpTyped.textContent ?? '').trim())";
/// This computer's place is written at most this often while the panel is open, so the cloud drive isn't kept busy.
const PLACE_EVERY: Duration = Duration::from_secs(10);
/// Another computer unused this long has been left: this one gets ready where it was.
const LEFT_MS: u64 = 20_000;
/// The session as last synced (`sync::fingerprint`), in the data folder.
const SYNCED_FILE: &str = "synced.json";
const SAVE_DELAY: Duration = Duration::from_millis(500);
/// Smallest panel, in logical pixels.
const MIN_SIZE: (f64, f64) = (360.0, 320.0);

pub struct App {
    window: Window,
    chrome: WebView,
    session: Session,
    session_path: PathBuf,
    reveal: Reveal,
    stay: bool,
    /// The tab whose video fills the screen.
    fullscreen: Option<TabId>,
    editing: bool,
    glass: bool,
    /// Windows: the foreground window when the panel began to show; only a change from it hides the panel.
    fg_at_show: Option<isize>,
    /// Which of our windows has focus, if any.
    focused: Option<WindowId>,
    monitor: Rect,
    monitor_id: MonitorId,
    /// Every monitor connected now.
    monitors: Vec<Monitor>,
    /// The monitor the panel is on: `monitor` (which has the hot spot), unless detached onto another.
    on: Rect,
    /// `on` minus taskbar, Dock and menu bar.
    area: Rect,
    /// The window's current size in screen units.
    win: (i32, i32),
    scale: f64,
    /// The window's scale changed, or it was sized for another one: fit it again at the next tick.
    refit: bool,
    /// When the scale last changed: just after it, resizes come from the system, not the user.
    scaled_at: Instant,
    /// Sliding out would cross the next screen (and with another scale there, Windows resizes the window): appear in place.
    no_slide: bool,
    /// The user is dragging the detached panel: where they hold it, in logical pixels from its corner.
    moving: Option<(f64, f64)>,
    start: Instant,
    dirty_since: Option<Instant>,
    last_phase: Phase,
    tabs: tabs::Tabs,
    pads: tabs::PadContexts,
    proxy: EventLoopProxy<UserEvent>,
    last_monitor_check: Instant,
    downloads: downloads::Downloads,
    torrents: torrents::Torrents,
    videos: videos::Videos,
    last_downloads_ui: Instant,
    mods: tao::keyboard::ModifiersState,
    /// The address box dropped below a tab, while it's open.
    addr_view: Option<WebView>,
    /// The open menu or Settings in the chrome, its corner radius, and whether it is Settings.
    menu: Option<(Rect, i32, bool)>,
    /// The floating downloads window, while downloads run and the user hasn't closed it.
    widget: Option<widget::Widget>,
    widget_closed: bool,
    /// Latest downloads list for the widget, not yet shown.
    widget_json: Option<String>,
    /// What this computer last wrote to or took from the sync folder (`sync::fingerprint`).
    sync_last: String,
    sync_mtime: Option<std::time::SystemTime>,
    /// Changes here still have to go to the sync folder (it was locked, or another computer's version came first).
    sync_retry: bool,
    last_sync_check: Instant,
    /// Clock readings at the last tick: a big jump means the computer slept.
    last_wall: SystemTime,
    last_tick: Instant,
    /// After a wake: when the views were asked to answer, and whether each did (chrome, then tabs).
    probe: Option<Probe>,
    /// The panel page was loaded again: draw it once it's up.
    ui_again: Option<Instant>,
    /// The computer slept since the last page check.
    woke: bool,
    last_probe: Instant,
    last_revive: Instant,
    /// What this computer last wrote as its place (`sync::device_fingerprint`), and the other computers' places as JSON for the UI.
    device_last: String,
    device_written: Instant,
    devices_json: String,
    /// When the user last did something in WebPad on this computer (epoch ms), also in earlier runs.
    used_at: u64,
    /// Where they are on each page used this run.
    places: std::collections::HashMap<TabId, Place>,
    /// What was last picked up from another computer: its last use, and all of it (`device_fingerprint`).
    taken: (u64, String),
    /// The tab picked up and its place, until the user does something here. Its page is still being
    /// loaded for them, so where it redirects (a sign-in, say) isn't saved or synced.
    picked: Option<(TabId, Option<Place>)>,
    /// The panel just opened: pick up now, whatever is newer.
    revealed: bool,
    /// When the Messenger tab was last sent back from the feed: once in 3 s, so a redirect can't loop.
    bounced: Option<Instant>,
    /// PDF links that asked for a new tab, by address, and their pad: if it's no PDF, it opens there.
    pdf_new_tab: std::collections::HashMap<String, session::PadId>,
    /// Tabs showing a PDF themselves while it's fetched for the PDF pad; `true` = they can go back.
    pdf_pages: std::collections::HashMap<TabId, bool>,
    /// Kept alive for as long as the icon should stay in the tray.
    tray: Option<tray::Tray>,
    /// The newer release found, if any: version and installer URL.
    update: Option<(String, String)>,
    /// macOS page zoom per tab, for this run only.
    zoom: std::collections::HashMap<TabId, f64>,
}

fn epoch_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

fn sync_mtime(dir: &std::path::Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(dir.join(drift_core::sync::FILE)).and_then(|m| m.modified()).ok()
}

fn data_dir() -> PathBuf {
    let dir = |q: &str, n: &str| directories::ProjectDirs::from("app", q, n).map(|d| d.data_dir().to_path_buf());
    let Some(new) = dir("webpad", "WebPad") else { return PathBuf::from(".") };
    // The app was called Drift: keep its pads, tabs and (on Windows) sign-ins.
    if let Some(old) = dir("drift", "Drift").filter(|o| o.is_dir() && !new.exists()) {
        if let Some(parent) = new.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Err(e) = std::fs::rename(&old, &new) {
            eprintln!("webpad: could not move old data from {}: {e}", old.display());
        }
    }
    new
}

fn monitors(target: &EventLoopWindowTarget<UserEvent>) -> Vec<Monitor> {
    let main = target.primary_monitor().map(|m| units::monitor_rect(&m));
    target
        .available_monitors()
        .map(|m| {
            let rect = units::monitor_rect(&m);
            Monitor { at: MonitorId { name: platform::monitor_name(&m), x: rect.x, y: rect.y }, rect, scale: units::scale(&m), main: main == Some(rect) }
        })
        .collect()
}

/// At start: the monitor the user chose, else the one under the pointer, else the main one.
fn pick_monitor(target: &EventLoopWindowTarget<UserEvent>, all: &[Monitor], chosen: Option<&MonitorId>) -> Monitor {
    let under = || units::pointer(target).and_then(|(x, y)| all.iter().find(|m| m.rect.contains(x, y)));
    let found = chosen.and_then(|id| layout::find_monitor(all, id)).or_else(under).or_else(|| all.iter().find(|m| m.main)).or_else(|| all.first());
    found.cloned().unwrap_or(Monitor { at: MonitorId::default(), rect: Rect { x: 0, y: 0, w: 1440, h: 900 }, scale: 1.0, main: true })
}

impl App {
    fn now_ms(&self) -> u64 {
        self.start.elapsed().as_millis() as u64
    }

    /// The panel's rect on screen when fully shown.
    fn panel_rect(&self) -> Rect {
        reveal::panel_rect(&self.session.settings, self.area, self.scale)
    }

    fn refresh_downloads(&mut self) {
        let mut rows: Vec<serde_json::Value> = serde_json::from_str(&self.downloads.ui_json()).unwrap_or_default();
        rows.extend(self.videos.rows());
        rows.extend(self.torrents.rows());
        let json = serde_json::Value::Array(rows).to_string();
        let _ = self.chrome.evaluate_script(&format!("renderDownloads({json})"));
        self.widget_json = Some(json);
        self.last_downloads_ui = Instant::now();
    }

    fn sync_widget(&mut self, target: &EventLoopWindowTarget<UserEvent>) {
        let n = self.downloads.active() + self.torrents.active() + self.videos.active();
        if n == 0 {
            self.widget = None;
            self.widget_closed = false; // the next download shows it again
            return;
        }
        if self.widget_closed {
            return;
        }
        if self.widget.is_none() {
            self.widget = widget::Widget::open(target, &self.proxy);
        }
        if let (Some(w), Some(json)) = (&mut self.widget, self.widget_json.take()) {
            w.show(&json, n, self.area, self.scale);
        }
    }

    /// A fresh view each time, so it's created above the page views and floats over the page.
    fn open_address(&mut self, tab: TabId, url: &str, x: f64, w: f64) {
        self.addr_view = None;
        let px = |v: f64| (v * self.scale).round() as i32;
        let grip = px(layout::GRIP as f64);
        let w = px(w.max(360.0)).min(self.win.0 - grip * 2);
        let x = px(x).clamp(grip, (self.win.0 - w - grip).max(grip));
        // Just under the top bar (one dock, vertical tabs), or just above the bottom tab pill.
        let y = if self.dock() { px(layout::DOCK_TOP_H as f64 + 2.0) } else if self.pill() { self.win.1 - px(layout::PILL_H as f64 + 36.0) } else { px(layout::TABBAR_H as f64 + 2.0) };
        let r = Rect { x, y, w, h: px(34.0) };
        // JSON is valid JS; "</" can't end the script early once escaped.
        let js = |v: String| v.replace("</", "<\\/");
        let html = include_str!("../assets/address.html")
            .replace("__TAB__", &js(serde_json::to_string(&tab.to_string()).unwrap_or_default()))
            .replace("__URL__", &js(serde_json::to_string(url).unwrap_or_default()));
        let p = self.proxy.clone();
        let built = platform::scrollbars(WebViewBuilder::new())
            .with_html(html)
            .with_transparent(true)
            .with_bounds(units::bounds(r))
            .with_ipc_handler(move |req| {
                let _ = p.send_event(UserEvent::Ipc(req.body().clone()));
            })
            .build_as_child(&self.window);
        match built {
            Ok(v) => {
                platform::fix_scale(&v, self.scale);
                let _ = v.focus();
                self.addr_view = Some(v);
            }
            Err(e) => eprintln!("webpad: address bar: {e}"),
        }
    }

    /// The chrome is one page under the page views. While a menu is open it goes above them, cut away
    /// where they are except for the menu, so the menu floats over the page.
    fn float_menu(&self) {
        let cut = self.menu.map(|(menu, r, _)| platform::Cut { size: self.win, panes: self.tabs.panes(), pane_radius: tabs::page_radius(self.scale), menu, menu_radius: r });
        platform::float_chrome(&self.chrome, cut);
    }

    fn close_address(&mut self) {
        if self.addr_view.take().is_some() {
            self.editing = false;
            if let Some(v) = self.tabs.active(&self.session) {
                let _ = v.focus();
            }
        }
    }

    /// Where downloads go: the folder used last, else the computer's Downloads.
    fn download_dir(&self) -> Option<PathBuf> {
        self.session.settings.download_dir.clone().filter(|d| d.is_dir()).or_else(|| directories::UserDirs::new()?.download_dir().map(PathBuf::from))
    }

    /// Tell the user something didn't work, in the downloads list.
    fn say_failed(&mut self, name: &str, error: &str) {
        self.downloads.add_note(name, error);
        self.refresh_downloads();
        if !(self.session.home && self.session.home_downloads) {
            let _ = self.chrome.evaluate_script("showDownloads()"); // the Downloads page shows it already
        }
    }

    /// The save dialog, starting in the folder used last time (else Downloads); remembers the choice.
    fn ask_save_path(&mut self, name: &str) -> Option<PathBuf> {
        let dir = self.download_dir();
        // Parented to the panel: the panel stays on top of other windows, so a dialog without a parent opened behind it.
        let mut dialog = rfd::FileDialog::new().set_title("Save download").set_parent(&self.window).set_file_name(name);
        if let Some(d) = dir {
            dialog = dialog.set_directory(d);
        }
        let path = dialog.save_file()?;
        self.session.settings.download_dir = path.parent().map(PathBuf::from);
        self.mark_dirty();
        Some(path)
    }

    /// A magnet link or .torrent: pick a folder (starting at the last one used), then hand it to the torrent engine.
    fn add_torrent(&mut self, url: &str) {
        let dir = self.download_dir();
        let mut dialog = rfd::FileDialog::new().set_title("Save torrent to folder").set_parent(&self.window);
        if let Some(d) = dir {
            dialog = dialog.set_directory(d);
        }
        let Some(folder) = dialog.pick_folder() else { return };
        self.torrents.add(url, &folder);
        self.session.settings.download_dir = Some(folder);
        self.mark_dirty();
        self.refresh_downloads();
    }

    /// PDFs are for reading: fetch to a cache, then open in the PDF pad; the bar's save button keeps a copy.
    fn fetch_pdf(&mut self, tab: TabId, url: &str, name: &str) {
        let dir = data_dir().join("pdf-cache");
        let _ = std::fs::create_dir_all(&dir);
        self.downloads.start(url, drift_core::files::unique_path(&dir, name), tab, true);
    }

    /// Opens a downloaded file (PDFs in the PDF pad, the rest in their own app) or shows it in its folder.
    fn open_file(&self, path: PathBuf, reveal: bool) {
        if !reveal && tabs::is_pdf(&path) && path.is_file() {
            let _ = self.proxy.send_event(UserEvent::OpenPdf(path, None));
        } else {
            downloads::open(&path, reveal);
        }
    }

    /// The bar's save button on a PDF tab: a copy of a cached PDF, or a fresh download of a web one.
    fn save_pdf(&mut self) {
        let Some((_, tab)) = self.session.active_tab() else { return };
        let Some(url) = self.session.pads.iter().flat_map(|p| &p.tabs).find(|t| t.id == tab).map(|t| t.url.clone()) else { return };
        let Ok(u) = url::Url::parse(&url) else { return };
        let name = u.path_segments().and_then(|mut s| s.next_back()).filter(|n| !n.is_empty()).unwrap_or("document.pdf");
        let name = percent_decode(name);
        let Some(dest) = self.ask_save_path(&name) else { return };
        if u.scheme() == "file" {
            if let Ok(src) = u.to_file_path() {
                if let Err(e) = drift_core::files::copy(&src, &dest) {
                    self.say_failed(&name, &format!("couldn't save it: {e}"));
                }
            }
        } else {
            self.downloads.start(&url, dest, tab, false);
            self.refresh_downloads();
            let _ = self.chrome.evaluate_script("showDownloads()");
        }
    }

    fn refresh_ui(&self) {
        // The page area, in CSS pixels, so split-view dividers can be drawn in the gaps between panes.
        let c = self.content_rect();
        let k = self.scale;
        let monitors = self.monitors.iter().map(|m| {
            let r = m.rect;
            serde_json::json!({"id": m.at, "x": r.x, "y": r.y, "w": r.w, "h": r.h, "main": m.main, "on": m.at == self.monitor_id})
        });
        let js = format!(
            "render(Object.assign({}, {{version: \"{}\", devices: {}, monitors: {}, content: {{x: {}, y: {}, w: {}, h: {}}}}}))",
            commands::ui_state_json(&self.session, self.stay, self.glass),
            env!("CARGO_PKG_VERSION"),
            self.devices_json,
            serde_json::Value::from_iter(monitors),
            c.x as f64 / k, c.y as f64 / k, c.w as f64 / k, c.h as f64 / k
        );
        let _ = self.chrome.evaluate_script(&js);
    }

    fn mark_dirty(&mut self) {
        self.dirty_since = Some(Instant::now());
    }

    fn save_now(&mut self) {
        tabs::set_download_dir(self.session.settings.download_dir.clone());
        if let Err(e) = session::save(&self.session_path, &self.session) {
            eprintln!("webpad: could not save session: {e}");
        }
        self.dirty_since = None;
        self.sync_push();
    }

    /// `fp` is now both here and in the sync folder. Kept on disk too, so changes that didn't make it
    /// into the folder before WebPad quit are known at the next start.
    fn set_synced(&mut self, fp: String) {
        let _ = std::fs::write(data_dir().join(SYNCED_FILE), &fp);
        self.sync_last = fp;
    }

    fn sync_push(&mut self) {
        self.sync_retry = false;
        let Some(dir) = self.session.settings.sync_dir.clone() else { return };
        let fp = drift_core::sync::fingerprint(&self.session);
        if fp == self.sync_last {
            return;
        }
        // Another computer's version came since we last looked: `sync_pull` first, never write over it.
        if sync_mtime(&dir) != self.sync_mtime {
            self.sync_retry = true;
            return;
        }
        match drift_core::sync::write(&dir, &self.session, epoch_ms()) {
            Ok(()) => {
                self.set_synced(fp);
                self.sync_mtime = sync_mtime(&dir);
            }
            Err(e) => {
                eprintln!("webpad: could not write to sync folder {}: {e}", dir.display());
                self.sync_retry = true;
            }
        }
    }

    /// Open Comms pages take the colors and See-through setting without a reload.
    fn restyle_comms(&self) {
        let js = self.session.settings.page_js();
        for t in self.session.pads.iter().filter(|p| p.comms).flat_map(|p| &p.tabs) {
            if let Some(v) = self.tabs.get(t.id) {
                let _ = v.evaluate_script(&js);
            }
        }
    }

    /// Light/dark for the panel, its menus and every page: macOS follows the app's appearance;
    /// WebView2 needs each profile told (the chrome's covers the address bar and downloads widget).
    fn apply_theme(&self) {
        use session::Theme;
        let t = self.session.settings.theme;
        self.window.set_theme(match t {
            Theme::System => None,
            Theme::Dark => Some(tao::window::Theme::Dark),
            Theme::Light => Some(tao::window::Theme::Light),
        });
        #[cfg(windows)]
        {
            use wry::WebViewExtWindows;
            let w = tabs::wry_theme(t);
            let _ = self.chrome.set_theme(w);
            for v in self.tabs.all() {
                let _ = v.set_theme(w);
            }
        }
    }

    /// Take what another computer wrote to the sync folder since we last looked.
    fn sync_pull(&mut self) {
        let Some(dir) = self.session.settings.sync_dir.clone() else { return };
        let m = sync_mtime(&dir);
        let Some(at) = m else {
            if dir.is_dir() {
                self.sync_mtime = None; // the file was deleted: ours goes there next
            }
            return;
        };
        if m == self.sync_mtime {
            return;
        }
        let Some(shared) = drift_core::sync::read(&dir) else {
            // Mid-download by the cloud drive: next look. Still unreadable a minute later: broken, ours may replace it.
            if at.elapsed().is_ok_and(|t| t > Duration::from_secs(60)) {
                self.sync_mtime = m;
            }
            return;
        };
        let (fp, ours) = (drift_core::sync::fingerprint(&shared.session), drift_core::sync::fingerprint(&self.session));
        if fp == self.sync_last || fp == ours {
            self.sync_mtime = m;
            if fp != self.sync_last {
                self.set_synced(fp);
            }
            return;
        }
        if ours != self.sync_last {
            // Both changed: keep ours aside, or wait until that works.
            if let Err(e) = drift_core::sync::backup(&dir, &self.session, epoch_ms()) {
                eprintln!("webpad: could not write to sync folder {}: {e}", dir.display());
                return;
            }
        }
        self.sync_mtime = m;
        drift_core::sync::adopt(&mut self.session, shared.session);
        self.set_synced(fp);
        if let Err(e) = session::save(&self.session_path, &self.session) {
            eprintln!("webpad: could not save session: {e}");
        }
        self.dirty_since = None;
        self.restyle_comms();
        self.apply_theme();
        self.relayout();
        self.sync_tabs();
        self.refresh_ui();
    }

    /// Tell the other computers where this one is, and list where they are, for Home's "pick up".
    fn sync_devices(&mut self) {
        let Some(dir) = self.session.settings.sync_dir.clone() else {
            if self.devices_json != "[]" {
                self.devices_json = "[]".into();
                self.refresh_ui();
            }
            return;
        };
        let mut here = drift_core::sync::here(&self.session, if self.used_at > 0 { self.used_at } else { epoch_ms() });
        here.used_at = self.used_at;
        here.place = here.tab.and_then(|t| self.places.get(&t)).filter(|p| p.url == here.url).cloned();
        let fp = drift_core::sync::device_fingerprint(&here);
        let due = self.device_written.elapsed() >= PLACE_EVERY || matches!(self.reveal.phase, Phase::Hidden);
        if due && fp != self.device_last && drift_core::sync::write_device(&dir, &here).is_ok() {
            self.device_last = fp;
            self.device_written = Instant::now();
        }
        let mut others = drift_core::sync::others(&dir, &self.session.settings.device_id);
        let revealed = std::mem::take(&mut self.revealed);
        if let Some(d) = drift_core::sync::newer(&others, self.used_at).filter(|_| self.fullscreen.is_none()) {
            let fp = drift_core::sync::device_fingerprint(&Device { title: String::new(), ..d.clone() });
            let left = epoch_ms().saturating_sub(d.used_at) >= LEFT_MS;
            if (revealed && fp != self.taken.1) || (left && d.used_at != self.taken.0) {
                let d = d.clone();
                if self.pick_up(&d) {
                    self.taken = (d.used_at, fp);
                }
            }
        }
        for d in &mut others {
            (d.used_at, d.place, d.tabs) = (0, None, Vec::new()); // the list doesn't show these: no redraw when they change
        }
        let json = serde_json::to_string(&others).unwrap_or_else(|_| "[]".into());
        if json != self.devices_json {
            self.devices_json = json;
            self.refresh_ui();
        }
    }

    /// Open the pad, tab and place another computer is at.
    fn pick_up(&mut self, d: &Device) -> bool {
        let in_step = drift_core::sync::fingerprint(&self.session) == self.sync_last;
        if !drift_core::sync::pick_up(&mut self.session, d) {
            return false;
        }
        if in_step {
            // Its address for the tab may be ahead of the shared file: writing ours now could undo a change on its way.
            self.set_synced(drift_core::sync::fingerprint(&self.session));
        }
        self.picked = d.tab.map(|t| (t, d.place.clone()));
        if let Some(t) = d.tab {
            self.tabs.start_paused(t);
            if let Some(v) = self.tabs.get(t) {
                if d.url.starts_with("http") && v.url().is_ok_and(|u| u != d.url) {
                    let p = self.proxy.clone();
                    let _ = v.evaluate_script_with_callback(TYPED_JS, move |r| {
                        if r.trim() != "true" {
                            let _ = p.send_event(UserEvent::Rebuild(t));
                        }
                    });
                } else {
                    self.go_to_place(t);
                }
            }
        }
        self.sync_tabs();
        self.refresh_ui();
        self.mark_dirty();
        true
    }

    fn go_to_place(&self, tab: TabId) {
        if let (Some((t, Some(place))), Some(v)) = (&self.picked, self.tabs.get(tab)) {
            if *t == tab {
                let _ = v.evaluate_script(&format!("window.__wpPlace && window.__wpPlace({})", serde_json::to_string(place).unwrap_or_default()));
            }
        }
    }

    /// The user did something here: this is now the computer the others pick up from.
    fn used(&mut self) {
        self.used_at = epoch_ms();
        self.picked = None;
    }

    /// Start syncing through a folder. If another computer already syncs there, take its setup
    /// (this computer's is copied into that folder first); otherwise this computer's goes there.
    fn choose_sync_folder(&mut self) {
        let Some(dir) = rfd::FileDialog::new().set_title("Pick a folder in iCloud Drive, OneDrive or Dropbox").set_parent(&self.window).pick_folder() else { return };
        self.session.settings.sync_dir = Some(dir.clone());
        self.sync_mtime = None;
        self.set_synced(String::new());
        self.sync_pull(); // keeps ours aside if the folder already has another computer's
        self.mark_dirty();
        self.refresh_ui();
    }

    /// Size the window and its views from the settings; position it for the current slide progress.
    fn relayout(&mut self) {
        if let Some(t) = self.fullscreen {
            return self.set_fullscreen(t, true);
        }
        let r = self.panel_rect();
        let min = |v: f64, room: i32| ((v * self.scale).round() as i32).min(room);
        self.window.set_min_inner_size(Some(units::size(min(MIN_SIZE.0, self.area.w), min(MIN_SIZE.1, self.area.h))));
        self.window.set_inner_size(units::size(r.w, r.h));
        self.fit_views((r.w, r.h));
        self.place();
    }

    fn fit_views(&mut self, (w, h): (i32, i32)) {
        self.win = (w, h);
        platform::fix_scale(&self.chrome, self.scale);
        let _ = self.chrome.set_bounds(units::bounds(Rect { x: 0, y: 0, w, h }));
        self.sync_tabs();
    }

    /// The user dragged a border: keep the new size; the next show re-anchors it to the hot spot.
    fn on_resized(&mut self) {
        if (units::scale_of(&self.window) - self.scale).abs() > 0.001 {
            self.refit = true;
        }
        if self.refit {
            return; // the system resized it for another display scale, not the user
        }
        let size = units::from_physical(&self.window, self.window.inner_size()); // the event's can be out of date
        if size == self.win || size.0 < 50 || size.1 < 50 {
            return; // our own set_inner_size, or a transient
        }
        if self.scaled_at.elapsed() < Duration::from_secs(1) {
            self.refit = true;
            return;
        }
        let old = self.win;
        self.fit_views(size);
        if self.tabs.panes().len() > 1 {
            self.refresh_ui(); // the dividers move too
        }
        // Only the side that was dragged: the other may be cut to fit a small screen.
        let st = &mut self.session.settings;
        if size.0 != old.0 {
            st.panel_width = (size.0 as f64 / self.scale).round() as u32;
        }
        if size.1 != old.1 {
            st.panel_height = (size.1 as f64 / self.scale).round() as u32;
        }
        if st.detached {
            let r = units::window_rect(&self.window); // the left or top border moves the corner too
            st.float_at = Some((r.x, r.y));
        }
        self.mark_dirty();
    }

    fn place(&self) {
        let p = self.reveal.progress(self.now_ms());
        let st = &self.session.settings;
        platform::set_opacity(&self.window, if st.detached { p } else { 1.0 });
        // A full-screen video fades where it is.
        let shown = if st.detached && self.fullscreen.is_some() { self.on } else { self.panel_rect() };
        let (x, y) = panel_pos(st.edge, self.monitor, shown, if self.no_slide || st.detached { 1.0 } else { p });
        self.window.set_outer_position(units::pos(x, y));
    }

    /// The detached panel follows the pointer until the button is let go, whole on the screen the
    /// pointer is on. Done here and not by the system, whose own window dragging snaps to screen edges.
    fn drag_panel(&mut self, (gx, gy): (f64, f64), (x, y): (f64, f64)) {
        if !platform::mouse_down() {
            self.moving = None;
            self.mark_dirty();
            return;
        }
        let Some(m) = self.monitors.iter().find(|m| m.rect.contains(x, y)) else { return };
        let area = if m.rect == self.on { self.area } else { platform::work_area(m.rect) };
        self.refit |= m.rect != self.on;
        let st = &mut self.session.settings;
        st.float_at = Some(((x - gx * m.scale).round() as i32, (y - gy * m.scale).round() as i32));
        let r = reveal::panel_rect(st, area, m.scale);
        st.float_at = Some((r.x, r.y));
        if !self.refit {
            self.place();
        }
    }

    /// Pages whose engine process died are brought back. macOS kills every page process when its
    /// graphics process crashes repeatedly (seen on Edgar's Mac: GPUProcessCrashedTooManyTimes,
    /// on a busy machine), and sleep can do the same; the pages then stay blank and frozen. Every
    /// 10 s each view is asked to answer: one that answers with an error (its process is gone), or
    /// after a wake doesn't answer at all within 5 s, is reloaded (the panel) or rebuilt (a tab, at
    /// its saved address). At most once every 30 s, so a struggling Mac isn't kept in a crash loop.
    fn check_wake(&mut self) {
        let wall = SystemTime::now();
        // The Mac's monotonic clock stops during sleep and the wall clock doesn't; take the bigger gap.
        let gap = wall.duration_since(self.last_wall).unwrap_or_default().max(self.last_tick.elapsed());
        (self.last_wall, self.last_tick) = (wall, Instant::now());
        if gap > Duration::from_secs(20) {
            self.woke = true;
        }
        if self.ui_again.is_some_and(|t| Instant::now() >= t) {
            self.ui_again = None;
            self.refresh_ui();
        }
        if self.probe.is_none() && (self.woke || self.last_probe.elapsed() >= Duration::from_secs(10)) {
            // 0: no answer yet, 1: answered, 2: answered with an error (macOS: the page's process is gone).
            let ask = |v: &wry::WebView| {
                let a = Arc::new(AtomicU8::new(0));
                let o = a.clone();
                // 3: answered, and something is playing: with sound, or a call. Feeds play muted videos on
                // their own, which kept their pages loaded for good.
                // 3 also when text typed into the page is still waiting to be sent, so it isn't let go.
                let js = format!("[...document.querySelectorAll('video,audio')].some(m => !m.paused && (!m.muted || m.srcObject)) || {TYPED_JS} ? 3 : 1");
                let _ = v.evaluate_script_with_callback(&js, move |r| o.store(match r.trim() { "1" => 1, "3" => 3, _ => 2 }, Ordering::Relaxed));
                a
            };
            let chrome = ask(&self.chrome);
            let tabs = self.tabs.ids().into_iter().filter_map(|t| self.tabs.get(t).map(|v| (t, ask(v)))).collect();
            self.probe = Some((Instant::now(), chrome, tabs));
            self.last_probe = Instant::now();
        }
        if self.probe.as_ref().is_some_and(|p| p.0.elapsed() >= Duration::from_secs(5)) {
            let Some((_, chrome, tabs)) = self.probe.take() else { return };
            let woke = std::mem::take(&mut self.woke);
            let dead = |a: &Answered| match a.load(Ordering::Relaxed) { 2 => true, 0 => woke, _ => false };
            let dead_tabs: Vec<TabId> = tabs.iter().filter(|(_, a)| dead(a)).map(|(t, _)| *t).collect();
            let chrome_dead = dead(&chrome);
            let playing: Vec<TabId> = tabs.iter().filter(|(_, a)| a.load(Ordering::Relaxed) == 3).map(|(t, _)| *t).collect();
            if self.tabs.tidy(&self.session, &playing, !matches!(self.reveal.phase, Phase::Hidden)) {
                self.sync_tabs();
            }
            if (chrome_dead || !dead_tabs.is_empty()) && self.last_revive.elapsed() >= Duration::from_secs(30) {
                self.last_revive = Instant::now();
                eprintln!("webpad: pages stopped (woke: {woke}); panel reloaded: {chrome_dead}; tabs rebuilt: {}", dead_tabs.len());
                if chrome_dead {
                    let _ = self.chrome.load_html(include_str!("../assets/chrome.html"));
                    self.menu = None;
                    self.float_menu();
                    self.ui_again = Some(Instant::now() + Duration::from_secs(2));
                }
                if !dead_tabs.is_empty() {
                    self.tabs.forget(&dead_tabs);
                    self.sync_tabs();
                }
            }
        }
    }

    fn sync_tabs(&mut self) {
        let content = self.content_rect();
        self.tabs.sync(&self.window, &self.session, content, self.scale, &mut self.pads, &self.proxy);
        if let Some(t) = self.fullscreen {
            if self.tabs.get(t).is_none() {
                return self.set_fullscreen(t, false); // its tab was closed
            }
            self.tabs.fill(t, Rect { x: 0, y: 0, w: self.win.0, h: self.win.1 });
        }
        if self.menu.is_some() {
            self.float_menu(); // pages may have moved, or a new one opened on top
        }
    }

    /// A video fills the whole screen, or goes back into the panel.
    fn set_fullscreen(&mut self, tab: TabId, on: bool) {
        if on {
            let m = self.on;
            self.fullscreen = Some(tab);
            self.win = (m.w, m.h); // before the resize, so on_resized takes it as our own
            platform::cover_screen(&self.window, true);
            self.window.set_outer_position(units::pos(m.x, m.y));
            self.window.set_inner_size(units::size(m.w, m.h));
            self.window.set_outer_position(units::pos(m.x, m.y)); // a Mac window can grow from its bottom corner
            let _ = self.chrome.set_bounds(units::bounds(Rect { x: 0, y: 0, w: m.w, h: m.h }));
            self.sync_tabs();
        } else if self.fullscreen == Some(tab) {
            self.fullscreen = None;
            platform::cover_screen(&self.window, false);
            self.relayout();
        }
    }

    /// Content area in window pixels.
    fn content_rect(&self) -> Rect {
        let st = &self.session.settings;
        let (w, h) = ((self.win.0 as f64 / self.scale) as i32, (self.win.1 as f64 / self.scale) as i32);
        let c = if self.dock() { layout::dock_content(w, h) } else { layout(st.edge, w, h, layout::tab_column(st), self.pill()).content };
        c.scaled(self.scale)
    }

    /// Pads and tabs in one dock; vertical tabs keep the side strip.
    fn dock(&self) -> bool {
        self.session.settings.dock && layout::tab_column(&self.session.settings) == 0
    }

    /// Tabs across, with the pill chosen for this pad (Comms and other pads each have a switch):
    /// the tab bar floats at the bottom.
    fn pill(&self) -> bool {
        let s = &self.session;
        let Some(p) = s.pads.iter().find(|p| Some(p.id) == s.selected_pad) else { return false };
        !s.home && layout::tab_column(&s.settings) == 0 && if p.comms { s.settings.comms_pill } else { s.settings.pads_pill }
    }

    fn apply(&mut self, c: Command, target: &EventLoopWindowTarget<UserEvent>, flow: &mut ControlFlow) {
        self.used();
        let by_key = matches!(c, Command::SelectTabIndex { .. } | Command::SelectPadIndex { .. } | Command::CloseActiveTab | Command::HibernateActiveTab | Command::ReopenClosedTab);
        let s = &mut self.session;
        match c {
            Command::AddPad { url } => {
                s.add_pad(&url);
            }
            Command::AddFavorite { url } => {
                s.add_favorite(&url);
            }
            Command::RemoveFavorite { url } => s.favorites.retain(|f| *f != url),
            Command::RemovePad { pad } => {
                s.remove_pad(pad);
                self.sync_tabs(); // drops the pad's views before its data goes
                if pad != session::PDF_PAD {
                    self.pads.remove(pad);
                }
            }
            Command::MovePad { pad, to } => s.move_pad(pad, to),
            Command::MoveTab { pad, tab, onto } => s.move_tab(pad, tab, onto),
            Command::SavePdf => {
                self.save_pdf();
                return;
            }
            Command::DownloadPause { id } | Command::DownloadResume { id } | Command::DownloadRemove { id } | Command::DownloadOpen { id } | Command::DownloadShow { id } => {
                let t = torrents::Torrents::owns(id);
                if videos::Videos::owns(id) {
                    match c {
                        Command::DownloadPause { .. } => self.videos.pause(id),
                        Command::DownloadResume { .. } => self.videos.resume(id),
                        Command::DownloadRemove { .. } => self.videos.remove(id),
                        _ => {
                            if let Some(p) = self.videos.path(id) {
                                self.open_file(p, matches!(c, Command::DownloadShow { .. }));
                            }
                        }
                    }
                    self.refresh_downloads();
                    return;
                }
                match c {
                    Command::DownloadPause { .. } if t => self.torrents.pause(id),
                    Command::DownloadResume { .. } if t => self.torrents.resume(id),
                    Command::DownloadRemove { .. } if t => self.torrents.remove(id),
                    _ if t => {
                        if let Some(p) = self.torrents.path(id) {
                            self.open_file(p, matches!(c, Command::DownloadShow { .. }));
                        }
                    }
                    Command::DownloadPause { .. } => self.downloads.pause(id),
                    Command::DownloadResume { .. } => self.downloads.resume(id),
                    Command::DownloadRemove { .. } => self.downloads.remove(id),
                    _ => {
                        if let Some(p) = self.downloads.path(id) {
                            self.open_file(p, matches!(c, Command::DownloadShow { .. }));
                        }
                    }
                }
                self.refresh_downloads();
                return;
            }
            Command::SelectPad { pad } => s.select_pad(pad),
            Command::RenamePad { pad, name } => s.rename_pad(pad, &name),
            Command::RenameTab { tab, name } => s.rename_tab(tab, &name),
            Command::Home => (s.home, s.home_downloads) = (true, false),
            Command::ShowDownloads => (s.home, s.home_downloads) = (true, true),
            Command::AddDownload { url } => {
                let url = url.trim().to_string();
                let name = url::Url::parse(&url).ok().and_then(|u| u.path_segments()?.next_back().filter(|n| !n.is_empty()).map(percent_decode)).unwrap_or_else(|| "download".into());
                if torrents::is_torrent(&url, &name) {
                    self.add_torrent(&url);
                } else if (url.starts_with("http://") || url.starts_with("https://")) && !name.contains('.') {
                    // A page, not a file (a YouTube link...): its video, in the best quality.
                    let dir = self.download_dir().unwrap_or_else(|| PathBuf::from("."));
                    self.videos.start(&url, 0, dir);
                    self.refresh_downloads();
                } else if url.starts_with("http://") || url.starts_with("https://") {
                    if let Some(path) = self.ask_save_path(&name) {
                        let tab = self.session.active_tab().map(|(_, t)| t).unwrap_or_default();
                        self.downloads.start(&url, path, tab, false);
                        self.refresh_downloads();
                    }
                }
                return;
            }
            Command::FindVideo { tab } => {
                if let Some(t) = s.pads.iter().flat_map(|p| &p.tabs).find(|t| t.id == tab) {
                    self.videos.find(t.url.clone());
                }
                return;
            }
            Command::GrabVideo { url, height } => {
                let dir = self.download_dir().unwrap_or_else(|| PathBuf::from("."));
                self.videos.start(&url, height, dir);
                self.refresh_downloads();
                let _ = self.chrome.evaluate_script("showDownloads()");
                return;
            }
            Command::OpenTorrentFile => {
                if let Some(f) = rfd::FileDialog::new().set_title("Open torrent file").set_parent(&self.window).add_filter("Torrent", &["torrent"]).pick_file() {
                    self.add_torrent(&f.to_string_lossy());
                }
                return;
            }
            Command::ChooseDownloadFolder => {
                let mut dialog = rfd::FileDialog::new().set_title("Save downloads to").set_parent(&self.window);
                if let Some(d) = s.settings.download_dir.clone().filter(|d| d.is_dir()) {
                    dialog = dialog.set_directory(d);
                }
                let Some(dir) = dialog.pick_folder() else { return };
                s.settings.download_dir = Some(dir);
            }
            Command::NewTab { pad } => {
                // New tabs open Google (Comms keeps its own app), straight into the address bar.
                let pad = if pad == session::PDF_PAD { s.web_pad(pad) } else { pad };
                let Some(home) = s.pads.iter().find(|p| p.id == pad).map(|p| if p.comms { p.home_url.clone() } else { session::NEW_TAB_URL.into() }) else { return };
                s.new_tab(pad, &home);
                self.sync_tabs();
                self.refresh_ui();
                self.mark_dirty();
                let _ = self.chrome.focus();
                let _ = self.chrome.evaluate_script("editActiveAddress()");
                return;
            }
            Command::CloseTab { pad, tab } => {
                let account = s.pads.iter().find(|p| p.id == pad).and_then(|p| p.tabs.iter().find(|t| t.id == tab)).and_then(|t| t.account);
                s.close_tab(pad, tab);
                if let Some(a) = account {
                    self.sync_tabs(); // drops the view before its sign-in data goes
                    self.pads.remove(a);
                }
            }
            Command::AddAccount { pad, url } => {
                s.add_account(pad, &url);
            }
            Command::SelectTab { pad, tab } => s.select_tab(pad, tab),
            Command::CommsHome { pad } => s.show_comms_home(pad),
            Command::SplitAdd { pad, tab } => {
                s.split_add(pad, tab);
            }
            Command::SplitRemove { pad, tab } => s.split_remove(pad, tab),
            Command::SetSplitSizes { pad, sizes } => s.set_split_sizes(pad, sizes),
            Command::SplitClear { pad } => s.split_clear(pad),
            Command::SetSplitRows { pad, on } => s.set_split_rows(pad, on),
            Command::SelectTabIndex { n } => {
                let Some(p) = s.selected_pad.and_then(|id| s.pads.iter().find(|p| p.id == id)) else { return };
                let Some(i) = commands::nth_index(n, p.tabs.len()) else { return };
                let (pad, tab) = (p.id, p.tabs[i].id);
                s.select_tab(pad, tab);
            }
            Command::NewActiveTab => {
                if s.selected_pad == Some(session::PDF_PAD) {
                    s.web_pad(session::PDF_PAD); // PDFs only: back to where this one came from
                }
                let Some(p) = s.selected_pad.and_then(|id| s.pads.iter().find(|p| p.id == id)) else { return };
                let (pad, home) = (p.id, if p.comms { p.home_url.clone() } else { session::NEW_TAB_URL.into() });
                s.new_tab(pad, &home);
                self.sync_tabs();
                self.refresh_ui();
                self.mark_dirty();
                // Like Chrome: straight into the address bar.
                let _ = self.chrome.focus();
                let _ = self.chrome.evaluate_script("editActiveAddress()");
                return;
            }
            Command::HibernateActiveTab => {
                let Some((pad, tab)) = s.active_tab() else { return };
                s.hibernate_tab(pad, tab);
            }
            Command::HibernateTab { pad, tab } => {
                s.hibernate_tab(pad, tab);
            }
            // Ctrl+Z while typing is the page's own undo.
            Command::ReopenClosedTab => {
                if self.editing {
                    return;
                }
                s.reopen_closed_tab();
            }
            Command::CloseActiveTab => s.close_active_tab(),
            Command::SelectPadIndex { n } => {
                let Some(i) = commands::nth_index(n, s.pads.len()) else { return };
                let pad = s.pads[i].id;
                s.select_pad(pad);
            }
            Command::Navigate { tab, url } => {
                self.close_address();
                let s = &mut self.session;
                let Some(url) = session::address_to_url(&url) else { return };
                if s.pad_of_tab(tab) == Some(session::PDF_PAD) {
                    let _ = self.proxy.send_event(UserEvent::NewTab(session::PDF_PAD, url));
                    return;
                }
                if session::is_pdf_url(&url) && self.tabs.get(tab).is_some() {
                    let _ = self.proxy.send_event(UserEvent::FetchPdf(tab, url));
                    return;
                }
                s.set_tab_url(tab, &url);
                if let Some(v) = self.tabs.get(tab) {
                    let _ = v.load_url(&url);
                }
            }
            Command::SetShields { pad, on } => {
                s.set_shields(pad, on);
                self.tabs.drop_pad(&self.session, pad); // rebuilt with or without blocking
            }
            Command::SetNotifications { pad, on } => {
                s.set_notifications(pad, on);
                self.tabs.drop_pad(&self.session, pad); // rebuilt with the new notify script
            }
            Command::SetEdge { edge } => {
                s.settings.edge = edge;
                self.relayout();
            }
            Command::SetMonitor { monitor } => {
                s.settings.monitor = Some(monitor);
                // The next tick moves the panel there (`check_monitors`).
                self.last_monitor_check = Instant::now().checked_sub(Duration::from_secs(1)).unwrap_or(self.last_monitor_check);
            }
            Command::SetDetached { on } => {
                let r = reveal::panel_rect(&s.settings, self.area, self.scale);
                s.settings.detached = on;
                s.settings.float_at.get_or_insert((r.x, r.y));
                self.refit = true; // its old place may be on another screen
            }
            Command::PinTab { pad, tab, on } => s.set_tab_pinned(pad, tab, on),
            Command::SetTabGroup { pad, tab, group } => s.set_tab_group(pad, tab, group.as_deref()),
            Command::SetSeeThrough { percent, light } => {
                s.settings.set_see_through(light, percent);
                self.restyle_comms();
            }
            Command::SetOpenAtLogin { on } => {
                s.settings.open_at_login = on;
                platform::set_open_at_login(on);
            }
            Command::SetBetas { on } => {
                s.settings.betas = on;
                updates::BETAS.store(on, Ordering::Relaxed);
                self.update = None; // it may be a beta
                updates::check_now(data_dir().join("updates"), self.proxy.clone());
            }
            Command::SetTabsCollapsed { on } => s.settings.tabs_collapsed = on,
            Command::SetVerticalTabs { on } => s.settings.vertical_tabs = on, // sync_tabs below re-fits the page
            Command::SetCommsPill { on } => s.settings.comms_pill = on,
            Command::SetPadsPill { on } => s.settings.pads_pill = on,
            Command::SetDock { on } => s.settings.dock = on,
            Command::SetColorIcons { on } => s.settings.color_icons = on,
            Command::SetColors { colors } => {
                s.settings.colors = colors.clean();
                self.restyle_comms();
            }
            Command::SetTheme { theme } => {
                s.settings.theme = theme;
                self.apply_theme();
            }
            Command::ToggleStay => self.stay = !self.stay,
            Command::Tuck => {
                let now = self.now_ms();
                self.reveal.tuck(now);
            }
            Command::Back | Command::Forward | Command::Reload => {
                if let Some(v) = self.tabs.active(&self.session) {
                    let _ = match c {
                        Command::Back => v.go_back(),
                        Command::Forward => v.go_forward(),
                        _ => v.reload(),
                    };
                }
                return;
            }
            Command::OpenInBrowser => {
                // Web pages only: anything else would go to whatever program the computer has for it.
                let web = |u: &String| u.starts_with("https://") || u.starts_with("http://");
                // The view knows where the page is now; the saved address lags on sites that move without loading (YouTube).
                let live = self.tabs.active(&self.session).and_then(|v| v.url().ok()).filter(web);
                let saved = || {
                    let (_, id) = self.session.active_tab()?;
                    self.session.pads.iter().flat_map(|p| &p.tabs).find(|t| t.id == id).map(|t| t.url.clone()).filter(web)
                };
                if let Some(url) = live.or_else(saved) {
                    platform::open_in_browser(&url);
                }
                return;
            }
            Command::ChooseSyncFolder => {
                self.choose_sync_folder();
                return;
            }
            Command::StopSync => s.settings.sync_dir = None,
            Command::PickUp { device } => {
                let Some(d) = s.settings.sync_dir.as_ref().and_then(|dir| drift_core::sync::read_device(dir, &device)) else { return };
                self.pick_up(&d);
                return;
            }
            Command::PinPad { pad, on } => s.pin_pad(pad, on),
            Command::SetDeviceName { name } => {
                let n: String = name.trim().chars().take(40).collect();
                if !n.is_empty() {
                    s.settings.device_name = n;
                }
            }
            Command::CheckUpdates => updates::check_now(data_dir().join("updates"), self.proxy.clone()),
            Command::InstallUpdate => {
                if let Some((_, url)) = self.update.clone() {
                    updates::install(data_dir().join("updates"), url, self.proxy.clone());
                }
            }
            Command::Quit => {
                self.save_now();
                *flow = ControlFlow::Exit;
                return;
            }
        }
        let _ = target;
        self.sync_tabs();
        self.refresh_ui();
        self.mark_dirty();
        if by_key {
            // The key came from the view just hidden, which loses focus; without this the next
            // shortcut lands nowhere.
            match self.tabs.active(&self.session) {
                Some(v) => {
                    let _ = v.focus();
                }
                None => {
                    let _ = self.chrome.focus();
                }
            }
        }
    }

    fn on_user_event(&mut self, e: UserEvent, target: &EventLoopWindowTarget<UserEvent>, flow: &mut ControlFlow) {
        match e {
            UserEvent::Ipc(body) => {
                if let Some(c) = commands::parse(&body) {
                    self.editing = false; // the click moved focus out of the page
                    self.apply(c, target, flow);
                } else if let Some((tab, url, x, w)) = addr_message(&body) {
                    self.open_address(tab, &url, x, w);
                } else if body.contains("\"addr_close\"") {
                    self.close_address();
                } else if let Some(dir) = resize_message(&body) {
                    let _ = self.window.drag_resize_window(dir); // macOS: unsupported, its native borders resize
                } else if let Some(hold) = move_message(&body) {
                    self.moving = self.session.settings.detached.then_some(hold);
                } else if body.contains("\"widget\":\"close\"") {
                    self.widget = None;
                    self.widget_closed = true;
                } else if body.contains("\"widget\":\"drag\"") {
                    if let Some(w) = &self.widget {
                        w.drag();
                    }
                } else if let Some(b) = editing_message(&body) {
                    self.editing = b;
                } else if let Some(at) = menu_message(&body, self.scale) {
                    self.menu = at;
                    self.float_menu();
                }
            }
            UserEvent::PageEditing(b) => self.editing = b,
            UserEvent::PagePressed => {
                self.used();
                if self.menu.is_some() {
                    let _ = self.chrome.evaluate_script("closeMenus()");
                }
            }
            UserEvent::Notify { tab, id, title, body } => {
                if self.session.pad_of_tab(tab).is_none() {
                    return;
                }
                let in_view = !self.session.home && self.session.active_tab().map(|(_, t)| t) == Some(tab) && matches!(self.reveal.phase, Phase::Shown);
                if !in_view {
                    self.session.mark_attention(tab);
                    self.refresh_ui();
                }
                // Home's "Needs you" shows the latest notification of each tab (JSON strings: safe in script).
                let q = |s: &str| serde_json::to_string(s).unwrap_or_default();
                let _ = self.chrome.evaluate_script(&format!("noteSeen(\"{tab}\", {}, {})", q(&title), q(&body)));
                let Some(pad) = self.session.pad_of_tab(tab).and_then(|p| self.session.pads.iter().find(|x| x.id == p)) else { return };
                if pad.notifications && !in_view {
                    notify::show(tab, id, &pad.name, &title, &body, self.proxy.clone());
                }
            }
            UserEvent::NotificationReply(tab, id, text) => {
                let js = format!("window.__webpadReply && window.__webpadReply({id}, {})", serde_json::Value::String(text));
                match self.tabs.get(tab) {
                    Some(v) => {
                        let _ = v.evaluate_script(&js); // answered in the background; the panel stays where it is
                    }
                    None => {
                        // Its page isn't running: open it like a click, then reply once it can.
                        self.on_user_event(UserEvent::NotificationClicked(tab, id), target, flow);
                        if let Some(v) = self.tabs.get(tab) {
                            let _ = v.evaluate_script(&js);
                        }
                    }
                }
            }
            UserEvent::NotificationClicked(tab, id) => {
                if let Some(pad) = self.session.pad_of_tab(tab) {
                    self.session.select_pad(pad);
                    self.session.select_tab(pad, tab);
                    let now = self.now_ms();
                    self.reveal.show_now(now);
                    self.sync_tabs();
                    self.refresh_ui();
                    self.mark_dirty();
                    if let Some(v) = self.tabs.get(tab) {
                        let _ = v.evaluate_script(&format!("window.__webpadNotifyClick && window.__webpadNotifyClick({id})"));
                    }
                }
            }
            UserEvent::LoadUrl(tab, url) => {
                if let Some(v) = self.tabs.get(tab) {
                    let _ = v.load_url(&url);
                }
            }
            UserEvent::DownloadStart { url, name, .. } if torrents::is_torrent(&url, &name) => {
                self.add_torrent(&url);
                let _ = self.chrome.evaluate_script("showDownloads()");
            }
            UserEvent::DownloadStart { tab, url, name } => {
                if tabs::is_pdf(std::path::Path::new(&name)) {
                    self.fetch_pdf(tab, &url, &name);
                } else if let Some(path) = self.ask_save_path(&name) {
                    self.downloads.start(&url, path, tab, false);
                    self.refresh_downloads();
                    let _ = self.chrome.evaluate_script("showDownloads()");
                }
            }
            UserEvent::DownloadEnded(id, hand_back) => {
                let (path, tab, url) = (self.downloads.path(id), self.downloads.tab(id), self.downloads.url(id));
                let pdf = self.downloads.view_only(id);
                if pdf.is_some_and(|s| s != Status::Done && (hand_back || s == Status::Failed)) {
                    // A sign-in, a refusal, or a page about a PDF: the page it came from has the site's cookies.
                    self.downloads.remove(id);
                    if let (Some(tab), Some(url), Some(path)) = (tab, url, path) {
                        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        match self.tabs.get(tab) {
                            Some(v) => {
                                let _ = v.evaluate_script(&tabs::pdf_fetch_js(&url, &name));
                            }
                            None => self.on_user_event(UserEvent::NotPdf(tab, url), target, flow),
                        }
                    }
                } else if hand_back {
                    // A sign-in page or refusal: the web view downloads it, with the site's cookies, to the same file.
                    self.downloads.remove(id);
                    if let (Some(tab), Some(url), Some(path)) = (tab, url, path) {
                        tabs::let_view_download(&url, path);
                        if let Some(v) = self.tabs.get(tab) {
                            let _ = v.load_url(&url);
                        }
                    }
                } else if let Some(p) = path.filter(|_| pdf == Some(Status::Done)) {
                    let _ = self.proxy.send_event(UserEvent::OpenPdf(p, tab));
                }
                self.downloads.save();
                self.refresh_downloads();
            }
            UserEvent::VideoFormats(json) => {
                let _ = self.chrome.evaluate_script(&format!("videoFormats({json})"));
            }
            UserEvent::VideoEnded => self.refresh_downloads(),
            UserEvent::Failed(name, error) => self.say_failed(&name, &error),
            // A beta found just before they were turned off: that check's own answer follows.
            UserEvent::UpdateFound(ver, _) if drift_core::update::is_beta(&ver) && !self.session.settings.betas => {}
            UserEvent::UpdateFound(ver, url) => {
                let _ = self.chrome.evaluate_script(&format!("showUpdate({})", serde_json::Value::String(ver.clone())));
                self.update = Some((ver, url));
            }
            UserEvent::UpdateChecked(err) => {
                let arg = err.map_or("null".to_string(), |e| serde_json::Value::String(e).to_string());
                let _ = self.chrome.evaluate_script(&format!("updateChecked({arg})"));
            }
            UserEvent::UpdateReady => {
                self.save_now();
                *flow = ControlFlow::Exit;
            }
            UserEvent::UpdateFailed(e) => {
                eprintln!("webpad: update failed: {e}");
                let _ = self.chrome.evaluate_script(&format!("updateFailed({})", serde_json::Value::String(e)));
            }
            UserEvent::Tray(tray::TrayAction::Quit) => {
                self.save_now();
                *flow = ControlFlow::Exit;
            }
            UserEvent::Tray(tray::TrayAction::Restart) => {
                self.save_now(); // the new one opens where this one leaves off
                match updates::relaunch() {
                    Ok(()) => std::process::exit(0), // saved above; nothing must keep this one alive
                    Err(e) => eprintln!("webpad: could not restart: {e}"),
                }
            }
            UserEvent::Tray(a) => {
                let now = self.now_ms();
                self.reveal.show_now(now);
                self.sync_tabs();
                self.refresh_ui();
                if matches!(a, tray::TrayAction::Settings) {
                    let _ = self.chrome.evaluate_script("openSettings()");
                }
            }
            UserEvent::SaveInPage(tab, url) => {
                if let Some(v) = self.tabs.get(tab) {
                    let _ = v.evaluate_script(&tabs::save_in_page_js(&url));
                }
            }
            UserEvent::FetchPdf(tab, url) => {
                let last = url::Url::parse(&url).ok().and_then(|u| u.path_segments()?.next_back().map(percent_decode)).unwrap_or_default();
                // The address picks the name: no folders, and always a .pdf.
                let name = drift_core::files::safe_name(&last);
                let stem = if tabs::is_pdf(std::path::Path::new(&name)) { &name[..name.len() - 4] } else { &name };
                let stem = stem.trim_matches(['.', ' ']);
                self.fetch_pdf(tab, &url, &format!("{}.pdf", if stem.is_empty() { "document" } else { stem }));
            }
            UserEvent::NotPdf(tab, url) => {
                if self.pdf_pages.remove(&tab).is_some() {
                    return; // the engine already shows it: it stays there
                }
                if let Some(pad) = self.pdf_new_tab.remove(&url) {
                    self.session.open_link(pad, &url);
                    self.sync_tabs();
                    self.refresh_ui();
                    self.mark_dirty();
                } else if let Some(v) = self.tabs.get(tab) {
                    tabs::open_as_page(&url);
                    // If the site sends it as a download, the web view saves it here and it opens as a PDF.
                    let dir = data_dir().join("pdf-cache");
                    tabs::let_view_download(&url, drift_core::files::unique_path(&dir, "document.pdf"));
                    let _ = v.evaluate_script(&tabs::open_page_js(&url));
                }
            }
            UserEvent::PageLoaded(tab) => {
                self.go_to_place(tab);
                // Let go while out of sight: back to where the user was in it, unless another computer's place wins.
                if self.tabs.came_back(tab) && self.picked.as_ref().is_none_or(|(t, _)| *t != tab) {
                    if let (Some(p), Some(v)) = (self.places.get(&tab).filter(|p| p.y > 0.0 || p.t > 0.0), self.tabs.get(tab)) {
                        let _ = v.evaluate_script(&format!("window.__wpPlace && window.__wpPlace({})", serde_json::to_string(p).unwrap_or_default()));
                    }
                }
                // Only the page on screen, so pages restored in the background don't pull the user away.
                if self.session.home || self.session.active_tab().is_none_or(|(p, t)| t != tab || p == session::PDF_PAD) {
                    return;
                }
                let p = self.proxy.clone();
                if let Some(v) = self.tabs.get(tab) {
                    let js = "document.contentType === 'application/pdf' ? [location.href, history.length > 1] : null";
                    let _ = v.evaluate_script_with_callback(js, move |r| {
                        if let Ok(Some((url, back))) = serde_json::from_str::<Option<(String, bool)>>(&r) {
                            let _ = p.send_event(UserEvent::PdfPage(tab, url, back));
                        }
                    });
                }
            }
            UserEvent::PdfPage(tab, url, back) => {
                if url.starts_with("http") && self.pdf_pages.insert(tab, back).is_none() {
                    self.on_user_event(UserEvent::FetchPdf(tab, url), target, flow);
                }
            }
            UserEvent::ViewDownloadDone(url, mut path, ok) => {
                // A file the page made itself (WhatsApp, Telegram): Save as, like their desktop apps.
                // Cancelled, it stays where it was saved (the download folder).
                if ok && (url.starts_with("blob:") || url.starts_with("data:")) {
                    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    if let Some(to) = self.ask_save_path(&name).filter(|to| *to != path) {
                        // rename fails across drives: copy, then remove the first copy.
                        if std::fs::rename(&path, &to).is_ok() || std::fs::copy(&path, &to).map(|_| std::fs::remove_file(&path)).is_ok() {
                            path = to;
                        }
                    }
                    if tabs::is_pdf(&path) {
                        let _ = self.proxy.send_event(UserEvent::OpenPdf(path, None));
                        return;
                    }
                }
                if ok {
                    downloads::mark_from_web(&path);
                }
                self.downloads.add_done(&url, path, ok);
                self.refresh_downloads();
                let _ = self.chrome.evaluate_script("showDownloads()");
            }
            UserEvent::OpenPdf(path, from) => {
                if self.session.open_pdf(&path, from).is_some() {
                    // The tab that showed this PDF itself goes back to its page, or goes.
                    match from.and_then(|t| Some((t, self.pdf_pages.remove(&t)?))) {
                        Some((t, true)) => {
                            if let Some(v) = self.tabs.get(t) {
                                let _ = v.go_back();
                            }
                        }
                        Some((t, false)) => self.session.drop_pdf_page(t),
                        None => {}
                    }
                    let now = self.now_ms();
                    self.reveal.show_now(now);
                    self.sync_tabs();
                    self.refresh_ui();
                    self.mark_dirty();
                }
            }
            UserEvent::Zoom(tab, dir) => {
                let z = self.zoom.entry(tab).or_insert(1.0);
                *z = commands::zoom_step(*z, dir);
                if let Some(v) = self.tabs.get(tab) {
                    let _ = v.zoom(*z);
                }
            }
            UserEvent::ContentRules(chunks) => platform::compile_rules(chunks),
            UserEvent::Place(tab, place, acted) => {
                if acted {
                    self.used();
                }
                if place.url.is_empty() {
                    return;
                }
                // Sites that change pages without loading one (YouTube, Gmail) only show up here.
                let old = self.session.pads.iter().flat_map(|p| &p.tabs).find(|t| t.id == tab).map(|t| t.url.clone());
                if old.is_some_and(|u| u != place.url) {
                    self.on_user_event(UserEvent::TabUrl(tab, place.url.clone()), target, flow);
                }
                self.places.insert(tab, place);
            }
            UserEvent::Rebuild(tab) => {
                self.tabs.forget(&[tab]);
                self.sync_tabs();
                if self.focused.is_some() {
                    if let Some(v) = self.tabs.active(&self.session) {
                        let _ = v.focus();
                    }
                }
            }
            UserEvent::TabUrl(tab, _) if self.picked.as_ref().is_some_and(|(t, _)| *t == tab) => {}
            UserEvent::TabUrl(tab, url) => {
                let quiet = self.bounced.is_none_or(|t| t.elapsed() > Duration::from_secs(3));
                if let Some(back) = self.session.page_url(tab, &url).filter(|_| quiet) {
                    self.bounced = Some(Instant::now());
                    if let Some(v) = self.tabs.get(tab) {
                        let _ = v.load_url(&back);
                    }
                }
                self.refresh_ui();
                self.mark_dirty();
            }
            UserEvent::ChatCounts(tab, json) => {
                let _ = self.chrome.evaluate_script(&format!("setCounts(\"{tab}\", {json})"));
            }
            UserEvent::TabTitle(tab, title) => {
                self.session.set_tab_title(tab, &title);
                self.refresh_ui(); // not saved on its own: some pages tick their title every second
            }
            UserEvent::PopupOpened => {
                // It would open under the video: leave fullscreen, like other browsers do.
                if let Some(v) = self.fullscreen.and_then(|t| self.tabs.get(t)) {
                    let _ = v.evaluate_script("document.exitFullscreen?.()");
                }
                platform::raise_popups();
            }
            UserEvent::Fullscreen(tab, on) => self.set_fullscreen(tab, on),
            UserEvent::PageDrop(tab, paths, (x, y)) => {
                let (x, y) = self.tabs.page_point(tab, (x, y), self.win.1);
                let (files, too_big) = tabs::drop_files(&paths);
                if let Some(v) = self.tabs.get(tab).filter(|_| !files.is_empty()) {
                    let _ = v.evaluate_script(&tabs::drop_js(files, x, y));
                }
                for name in too_big {
                    self.say_failed(&name, "too big to drop on a page (100 MB at most)");
                }
            }
            UserEvent::NewTab(_, url) if url.starts_with("magnet:") => self.add_torrent(&url),
            UserEvent::NewTab(pad, url) if session::is_pdf_url(&url) && self.session.pads.iter().any(|p| p.id == pad && p.selected_tab.is_some_and(|t| self.tabs.get(t).is_some())) => {
                let Some(tab) = self.session.pads.iter().find(|p| p.id == pad).and_then(|p| p.selected_tab) else { return };
                self.pdf_new_tab.insert(url.clone(), pad);
                self.on_user_event(UserEvent::FetchPdf(tab, url), target, flow);
            }
            UserEvent::NewTab(pad, url) => {
                self.session.open_link(pad, &url);
                self.sync_tabs();
                self.refresh_ui();
                self.mark_dirty();
            }
        }
    }

    /// Another monitor chosen, one unplugged, or a resolution changed: move to the right monitor and re-fit.
    fn check_monitors(&mut self, target: &EventLoopWindowTarget<UserEvent>) {
        let all = monitors(target);
        let Some(found) = layout::pick_monitor(&all, self.session.settings.monitor.as_ref(), &self.monitor_id, self.panel_rect()).cloned() else { return };
        let m = found.rect;
        let st = &self.session.settings;
        // Detached: sized for the screen it was put on, or the hot spot's while that one is unplugged.
        let float = st.float_at.filter(|_| st.detached).and_then(|(x, y)| all.iter().find(|o| o.rect.contains(x as f64, y as f64)));
        let (on, scale) = float.map_or((m, found.scale), |o| (o.rect, o.scale));
        if found.at != self.monitor_id || all != self.monitors {
            self.monitor_id = found.at;
            self.monitors = all;
            self.refresh_ui();
        }
        let area = platform::work_area(on);
        let st = &self.session.settings;
        let shown = reveal::panel_rect(st, area, scale);
        let (x, y) = panel_pos(st.edge, m, shown, 0.0);
        let hidden = Rect { x, y, ..shown };
        self.no_slide = self.monitors.iter().any(|o| o.rect != m && o.rect.overlaps(&hidden));
        if std::mem::take(&mut self.refit) || m != self.monitor || on != self.on || scale != self.scale || area != self.area {
            if scale != self.scale {
                self.scaled_at = Instant::now();
                self.close_address(); // it and the menus were placed at the old scale
                let _ = self.chrome.evaluate_script("rescaled()");
            }
            self.monitor = m;
            self.on = on;
            self.area = area;
            self.scale = scale;
            self.relayout();
            self.refresh_ui();
        }
    }

    /// One step of the reveal animation. Returns how long to wait before the next one.
    fn tick(&mut self, target: &EventLoopWindowTarget<UserEvent>) -> Duration {
        let now = self.now_ms();
        let pointer = units::pointer(target).unwrap_or((-1e9, -1e9));
        // Windows: focused = the panel is foreground, or nothing new has come forward since it began to
        // show (SetForegroundWindow can be refused). Once the panel is foreground, any other window hides it.
        let fg = platform::foreground();
        if fg.is_some() && fg == platform::hwnd(&self.window) {
            self.fg_at_show = fg;
        }
        let app_focused = match (fg, self.fg_at_show) {
            (Some(fg), Some(at_show)) => fg == at_show,
            _ => self.focused.is_some(),
        };
        let inputs = Inputs {
            now_ms: now,
            pointer,
            monitor: self.monitor,
            // Shown: where the window really is, which differs from panel_rect() after a resize drag.
            panel: if matches!(self.reveal.phase, Phase::Shown) { units::window_rect(&self.window) } else { self.panel_rect() },
            // Settings too: picking another hot spot or screen moves the panel out from under the pointer.
            editing: self.editing || self.menu.is_some_and(|(_, _, settings)| settings),
            pinned: self.stay || self.fullscreen.is_some(),
            app_focused,
            detached: self.session.settings.detached,
        };
        match self.moving {
            Some(hold) => self.drag_panel(hold, pointer), // over the hot spot too, without hiding
            None => self.reveal.tick(self.session.settings.edge, &inputs),
        }

        let phase = self.reveal.phase;
        let changed = phase != self.last_phase;
        if changed {
            match phase {
                Phase::Showing { .. } if matches!(self.last_phase, Phase::Hidden) => {
                    platform::before_show(target);
                    self.fg_at_show = platform::foreground();
                    if self.session.settings.detached {
                        platform::cloak(&self.window, true); // not one solid frame before the fade
                        self.window.set_visible(true);
                        self.place();
                        platform::cloak(&self.window, false);
                    } else {
                        self.window.set_visible(true);
                    }
                    self.tabs.wake(&self.session);
                    self.revealed = true;
                }
                Phase::Hidden => {
                    self.addr_view = None;
                    let had_focus = self.focused.is_some();
                    self.editing = false;
                    self.window.set_visible(false);
                    platform::give_back_focus(target, had_focus);
                }
                _ => {}
            }
            self.last_phase = phase;
        }
        if changed || matches!(phase, Phase::Showing { .. } | Phase::Hiding { .. }) {
            self.place();
        }
        if self.reveal.wants_focus() {
            self.window.set_focus();
            // Assume we got it; a Focused(false) from the OS corrects this.
            self.focused = Some(self.window.id());
            match self.tabs.active(&self.session) {
                Some(v) => {
                    let _ = v.focus();
                }
                None => {
                    let _ = self.chrome.focus();
                }
            }
        }

        if self.refit || self.last_monitor_check.elapsed() >= Duration::from_secs(1) {
            self.last_monitor_check = Instant::now();
            self.check_monitors(target);
        }
        if (self.downloads.running() || self.torrents.active() > 0 || self.videos.active() > 0) && self.last_downloads_ui.elapsed() >= Duration::from_millis(500) {
            self.refresh_downloads();
            if self.last_monitor_check.elapsed() < Duration::from_millis(40) {
                self.downloads.save(); // about once a second: progress survives a crash
            }
        }
        self.sync_widget(target);
        if self.revealed || self.last_sync_check.elapsed() >= Duration::from_secs(2) {
            self.last_sync_check = Instant::now();
            self.sync_pull();
            if self.sync_retry {
                self.sync_push();
            }
            self.sync_devices();
        }
        if self.dirty_since.is_some_and(|t| t.elapsed() >= SAVE_DELAY) {
            self.sync_pull(); // before writing ours; it saves too if it took theirs
            if self.dirty_since.is_some() {
                self.save_now();
            }
        }
        self.check_wake();
        match phase {
            // 8 ms: a step for every frame on 120 Hz screens (ProMotion, gaming monitors); 60 Hz ones just show every other.
            Phase::Showing { .. } | Phase::Hiding { .. } => Duration::from_millis(8),
            _ if self.moving.is_some() => Duration::from_millis(8),
            _ => Duration::from_millis(30),
        }
    }
}

/// `Report%20Q4.pdf` → `Report Q4.pdf`.
fn percent_decode(s: &str) -> String {
    url::form_urlencoded::parse(format!("x={}", s.replace('+', "%2B")).as_bytes()).next().map(|(_, v)| v.into_owned()).unwrap_or_else(|| s.to_string())
}

/// `{"addr":{"tab":..,"url":..,"x":..,"w":..}}` from chrome.html: open the address box under a tab.
fn addr_message(body: &str) -> Option<(TabId, String, f64, f64)> {
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    let a = v.get("addr")?;
    Some((a.get("tab")?.as_str()?.parse().ok()?, a.get("url")?.as_str()?.to_string(), a.get("x")?.as_f64()?, a.get("w")?.as_f64()?))
}

/// `{"move":[x,y]}` from chrome.html: the user drags the detached panel, holding it there (CSS pixels from its corner).
fn move_message(body: &str) -> Option<(f64, f64)> {
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    Some((v["move"][0].as_f64()?, v["move"][1].as_f64()?))
}

/// `{"menu":{"x":..,"y":..,"w":..,"h":..,"r":..,"settings":..}}` (CSS pixels) or `{"menu":null}` from chrome.html:
/// where the open menu is, in screen units.
fn menu_message(body: &str, scale: f64) -> Option<Option<(Rect, i32, bool)>> {
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    let m = v.get("menu")?;
    if m.is_null() {
        return Some(None);
    }
    let px = |k: &str| Some((m.get(k)?.as_f64()? * scale).round() as i32);
    Some(Some((Rect { x: px("x")?, y: px("y")?, w: px("w")?, h: px("h")? }, px("r")?, m.get("settings")?.as_bool()?)))
}

/// `{"resize":"nw"}` from chrome.html: a mouse-down on the panel's border.
fn resize_message(body: &str) -> Option<ResizeDirection> {
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    Some(match v.get("resize")?.as_str()? {
        "n" => ResizeDirection::North,
        "s" => ResizeDirection::South,
        "e" => ResizeDirection::East,
        "w" => ResizeDirection::West,
        "ne" => ResizeDirection::NorthEast,
        "nw" => ResizeDirection::NorthWest,
        "se" => ResizeDirection::SouthEast,
        "sw" => ResizeDirection::SouthWest,
        _ => return None,
    })
}

/// `{"editing":true}` from chrome.html or editing.js.
pub fn editing_message(body: &str) -> Option<bool> {
    serde_json::from_str::<serde_json::Value>(body).ok()?.get("editing")?.as_bool()
}

fn main() -> wry::Result<()> {
    let data = data_dir();
    // One WebPad at a time: a second copy (login item + opening the app, or a restart that started
    // before the old one ended) shares the same page data and shows blank pages. Held until exit.
    let _ = std::fs::create_dir_all(&data);
    let lock = std::fs::File::create(data.join("webpad.lock"));
    if let Ok(f) = &lock {
        if f.try_lock().is_err() {
            eprintln!("webpad: already running");
            return Ok(());
        }
    }
    let mut session_path = data.join("session.json");
    let session = match session::load(&session_path) {
        Ok(s) => s,
        Err(e) => {
            // Locked or unreadable (antivirus, sync tools): never save over it; this run keeps its own file.
            eprintln!("webpad: could not read {}: {e}", session_path.display());
            session_path = data.join("session-unreadable-run.json");
            Session::default()
        }
    };
    let mut session = session;
    session.ensure_comms();
    session.gather_pdfs();
    tabs::set_download_dir(session.settings.download_dir.clone());
    if session.settings.device_id.is_empty() {
        session.settings.device_id = session::PadId::new_v4().to_string();
    }
    if session.settings.device_name.trim().is_empty() {
        session.settings.device_name = platform::device_name();
    }

    #[allow(unused_mut)]
    let mut event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    platform::configure_event_loop(&mut event_loop);
    let proxy: EventLoopProxy<UserEvent> = event_loop.create_proxy();

    let all_monitors = monitors(&event_loop);
    let Monitor { at: monitor_id, rect: monitor, scale, .. } = pick_monitor(&event_loop, &all_monitors, session.settings.monitor.as_ref());
    let area = platform::work_area(monitor);
    let px = |v: f64| (v * scale).round() as i32;
    let st = &session.settings;
    let shown = reveal::panel_rect(st, area, scale); // on the hot spot's screen; the first tick finds a detached panel's own
    let (x, y) = panel_pos(st.edge, monitor, shown, 0.0);
    let builder = WindowBuilder::new()
        .with_title("WebPad")
        .with_decorations(false)
        .with_always_on_top(true)
        .with_resizable(true)
        .with_min_inner_size(units::size(px(MIN_SIZE.0), px(MIN_SIZE.1)))
        .with_transparent(true)
        .with_visible(false)
        .with_visible_on_all_workspaces(true)
        .with_inner_size(units::size(shown.w, shown.h))
        .with_position(units::pos(x, y));
    let window = platform::window_builder(builder).build(&event_loop).expect("create panel window");
    let applied = material::apply(&window);
    platform::round_corners(&window, material::RADIUS);
    let app_open_at_login = session.settings.open_at_login;

    let ipc_proxy = proxy.clone();
    let chrome = platform::scrollbars(WebViewBuilder::new())
        .with_html(include_str!("../assets/chrome.html"))
        .with_initialization_script(if cfg!(target_os = "macos") { include_str!("../assets/keys.js") } else { "" })
        .with_drag_drop_handler(tabs::pdf_drop_handler(proxy.clone()))
        .with_transparent(true)
        .with_bounds(units::bounds(Rect { x: 0, y: 0, w: shown.w, h: shown.h }))
        .with_ipc_handler(move |req| {
            let _ = ipc_proxy.send_event(UserEvent::Ipc(req.body().clone()));
        })
        .build_as_child(&window)?;

    platform::attach_keys(&chrome, &proxy);
    notify::init();
    if !cfg!(debug_assertions) {
        platform::set_open_at_login(app_open_at_login); // also re-points it if the app moved
    }
    platform::start_shields(&proxy);
    if std::env::args().any(|a| a == "--test-notify") {
        notify::show(uuid::Uuid::nil(), 0, "WebPad", "WebPad", "Notifications work.", proxy.clone());
    }

    let proxy_dl = proxy.clone();
    let downloads = downloads::Downloads::load(data.join("downloads.json"), proxy_dl.clone());
    if session_path.ends_with("session.json") {
        // PDFs fetched for reading go once their tab is closed. Not when the session couldn't be read: its tabs are unknown.
        let open = session.pads.iter().flat_map(|p| &p.tabs).filter_map(|t| url::Url::parse(&t.url).ok()?.to_file_path().ok());
        let keep: Vec<_> = open.chain(downloads.paths()).filter_map(|p| Some(p.file_name()?.to_owned())).collect();
        drift_core::files::clean_dir(&data.join("pdf-cache"), &keep);
    }
    let mut app = App {
        window,
        chrome,
        session,
        session_path,
        reveal: Reveal::new(),
        stay: false,
        fullscreen: None,
        editing: false,
        glass: applied,
        fg_at_show: None,
        focused: None,
        monitor,
        monitor_id,
        monitors: all_monitors,
        on: monitor,
        area,
        win: (shown.w, shown.h),
        scale,
        refit: true, // it may have been created on a screen with another scale
        scaled_at: Instant::now(),
        no_slide: false,
        moving: None,
        start: Instant::now(),
        dirty_since: None,
        last_phase: Phase::Hidden,
        tabs: tabs::Tabs::new(),
        pads: tabs::PadContexts::new(&data),
        proxy,
        last_monitor_check: Instant::now(),
        zoom: Default::default(),
        downloads,
        torrents: torrents::Torrents::load(data.join("torrents"), proxy_dl.clone()),
        videos: videos::Videos::new(data.join("tools"), proxy_dl.clone()),
        last_downloads_ui: Instant::now(),
        mods: Default::default(),
        addr_view: None,
        menu: None,
        pdf_new_tab: Default::default(),
        pdf_pages: Default::default(),
        widget: None,
        widget_closed: false,
        widget_json: None,
        sync_last: String::new(),
        sync_mtime: None,
        sync_retry: false,
        last_sync_check: Instant::now(),
        last_wall: SystemTime::now(),
        last_tick: Instant::now(),
        probe: None,
        ui_again: None,
        woke: false,
        last_probe: Instant::now(),
        last_revive: Instant::now().checked_sub(Duration::from_secs(60)).unwrap_or_else(Instant::now),
        device_last: String::new(),
        device_written: Instant::now(),
        used_at: 0,
        places: Default::default(),
        taken: Default::default(),
        picked: None,
        revealed: false,
        devices_json: "[]".into(),
        bounced: None,
        tray: None,
        update: None,
    };
    let fp = drift_core::sync::fingerprint(&app.session);
    app.sync_last = std::fs::read_to_string(data.join(SYNCED_FILE)).unwrap_or_else(|_| fp.clone());
    app.sync_retry = app.sync_last != fp;
    let st = &app.session.settings;
    app.used_at = st.sync_dir.as_ref().and_then(|d| drift_core::sync::read_device(d, &st.device_id)).map_or(0, |d| d.used_at);
    app.apply_theme();
    app.refresh_downloads();
    app.sync_tabs();
    app.refresh_ui();

    event_loop.run(move |event, target, flow| {
        let _held = &lock;
        match event {
        Event::NewEvents(StartCause::Init) => {
            app.tray = tray::install(&app.proxy);
            platform::edit_menu();
            updates::BETAS.store(app.session.settings.betas, Ordering::Relaxed);
            updates::watch(data_dir().join("updates"), app.proxy.clone());
            *flow = ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(30));
        }
        Event::NewEvents(StartCause::ResumeTimeReached { .. }) => {
            let wait = app.tick(target);
            if *flow != ControlFlow::Exit {
                *flow = ControlFlow::WaitUntil(Instant::now() + wait);
            }
        }
        Event::UserEvent(e) => app.on_user_event(e, target, flow),
        Event::WindowEvent { window_id, event, .. } => match event {
            WindowEvent::Focused(true) => app.focused = Some(window_id),
            WindowEvent::ModifiersChanged(m) => app.mods = m,
            // Focus on the window itself rather than a view (after one closes): shortcuts still work.
            WindowEvent::KeyboardInput { event, .. } if event.state == tao::event::ElementState::Pressed && !event.repeat => {
                let key = format!("{:?}", event.physical_key);
                let key = key.strip_prefix("Digit").or_else(|| key.strip_prefix("Key")).and_then(|k| k.chars().next()).filter(|_| key.len() <= 6);
                let m = app.mods;
                if let Some(cmd) = key.and_then(|k| commands::shortcut(k, m.control_key() || m.super_key(), m.alt_key(), m.shift_key())) {
                    app.on_user_event(UserEvent::Ipc(cmd), target, flow);
                }
            }
            WindowEvent::Focused(false) => {
                if app.focused == Some(window_id) {
                    app.focused = None;
                }
            }
            // Not right here: Windows moves and resizes the window itself once this event is handled.
            WindowEvent::ScaleFactorChanged { .. } => (app.refit, app.scaled_at) = (true, Instant::now()),
            WindowEvent::Resized(_) if window_id == app.window.id() => app.on_resized(),
            WindowEvent::CloseRequested if window_id == app.window.id() => {
                app.save_now();
                *flow = ControlFlow::Exit;
            }
            _ => {}
        },
        Event::LoopDestroyed => app.save_now(),
        _ => {}
    }});
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_message_scales_and_clears() {
        let at = menu_message(r#"{"menu":{"x":10,"y":20.5,"w":100,"h":50,"r":14,"settings":true}}"#, 2.0);
        assert_eq!(at, Some(Some((Rect { x: 20, y: 41, w: 200, h: 100 }, 28, true))));
        assert_eq!(menu_message(r#"{"menu":null}"#, 2.0), Some(None));
        assert_eq!(menu_message(r#"{"editing":true}"#, 2.0), None);
    }
}
