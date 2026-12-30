//! WebPad's own downloader: each file in up to 16 byte ranges fetched at once, pause and resume,
//! progress saved across restarts. Files the engine can't fetch go back to the web view.
use crate::UserEvent;
use drift_core::download::{restore, Download, DownloadId, Part, Status};
use drift_core::fetch::{self, Outcome};
use drift_core::session::TabId;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tao::event_loop::EventLoopProxy;


struct Item {
    d: Arc<Mutex<Download>>,
    stop: Arc<AtomicBool>,
    tab: Option<TabId>,
    /// For the speed shown in the list: bytes and time at the last render.
    last: (u64, Instant),
    speed: f64,
}

pub struct Downloads {
    items: Vec<Item>,
    /// Failures with nothing to resume (a torrent that couldn't start, a copy that failed): id, name, why. Not saved.
    notes: Vec<(DownloadId, String, String)>,
    file: PathBuf,
    proxy: EventLoopProxy<UserEvent>,
}

impl Downloads {
    pub fn load(file: PathBuf, proxy: EventLoopProxy<UserEvent>) -> Self {
        let saved = std::fs::read_to_string(&file).map(|s| restore(&s)).unwrap_or_default();
        let items = saved.into_iter().filter(|d| !d.view_only).map(|d| item(d, None)).collect();
        Downloads { items, notes: Vec::new(), file, proxy }
    }

    pub fn start(&mut self, url: &str, path: PathBuf, tab: TabId, view_only: bool) {
        let mut d = Download::new(url, path);
        d.view_only = view_only;
        let it = item(d, Some(tab));
        spawn(&it, self.proxy.clone());
        self.items.insert(0, it);
        self.save();
    }

    /// A file the web view downloaded itself, listed as done (or failed) so it shows with the others.
    pub fn add_done(&mut self, url: &str, path: PathBuf, ok: bool) {
        let size = std::fs::metadata(&path).map(|m| m.len()).ok();
        let mut d = Download::new(url, path);
        d.plan(size, false);
        if let (Some(s), Some(p)) = (size, d.parts.first_mut()) {
            p.done = s;
        }
        d.status = if ok && size.is_some() { Status::Done } else { Status::Failed };
        if d.status == Status::Failed {
            d.error = Some("The page's download didn't finish".into());
        }
        self.items.insert(0, item(d, None));
        self.save();
    }

    pub fn add_note(&mut self, name: &str, error: &str) {
        self.notes.insert(0, (DownloadId::new_v4(), name.into(), error.into()));
    }

    pub fn paths(&self) -> impl Iterator<Item = PathBuf> + '_ {
        self.items.iter().map(|i| i.d.lock().unwrap().path.clone())
    }

    fn find(&self, id: DownloadId) -> Option<&Item> {
        self.items.iter().find(|i| i.d.lock().unwrap().id == id)
    }

    pub fn pause(&self, id: DownloadId) {
        if let Some(i) = self.find(id) {
            i.stop.store(true, Ordering::Relaxed);
        }
    }

    pub fn resume(&mut self, id: DownloadId) {
        let proxy = self.proxy.clone();
        let Some(i) = self.items.iter_mut().find(|i| i.d.lock().unwrap().id == id) else { return };
        let mut d = i.d.lock().unwrap();
        if matches!(d.status, Status::Paused | Status::Failed) {
            d.prepare_resume();
            drop(d);
            i.stop = Arc::new(AtomicBool::new(false));
            spawn(i, proxy);
        }
    }

    /// Stops it and forgets it; a file that never finished is deleted.
    pub fn remove(&mut self, id: DownloadId) {
        self.pause(id);
        self.notes.retain(|n| n.0 != id);
        self.items.retain(|i| {
            let d = i.d.lock().unwrap();
            if d.id != id {
                return true;
            }
            if d.status != Status::Done {
                let _ = std::fs::remove_file(&d.path);
            }
            false
        });
        self.save();
    }

    pub fn path(&self, id: DownloadId) -> Option<PathBuf> {
        self.find(id).map(|i| i.d.lock().unwrap().path.clone())
    }

    pub fn url(&self, id: DownloadId) -> Option<String> {
        self.find(id).map(|i| i.d.lock().unwrap().url.clone())
    }

    /// How a PDF fetched only to be read stands; None for any other download.
    pub fn view_only(&self, id: DownloadId) -> Option<Status> {
        self.find(id).and_then(|i| {
            let d = i.d.lock().unwrap();
            d.view_only.then_some(d.status)
        })
    }

    pub fn tab(&self, id: DownloadId) -> Option<TabId> {
        self.find(id).and_then(|i| i.tab)
    }

    pub fn running(&self) -> bool {
        self.items.iter().any(|i| i.d.lock().unwrap().status == Status::Running)
    }

    /// Running downloads the user asked for (not PDFs fetched for reading).
    pub fn active(&self) -> usize {
        self.items.iter().filter(|i| { let d = i.d.lock().unwrap(); d.status == Status::Running && !d.view_only }).count()
    }

    pub fn save(&self) {
        let all: Vec<Download> = self.items.iter().map(|i| i.d.lock().unwrap().clone()).collect();
        if let Ok(json) = serde_json::to_string(&all) {
            let tmp = self.file.with_extension("tmp");
            if std::fs::write(&tmp, json).is_ok() {
                let _ = std::fs::rename(&tmp, &self.file);
            }
        }
    }

    /// The list chrome.html shows, with each running download's speed since the last call.
    pub fn ui_json(&mut self) -> String {
        let now = Instant::now();
        let notes = self.notes.iter().map(|(id, name, error)| {
            serde_json::json!({ "id": id, "name": name, "received": 0, "total": null, "status": Status::Failed, "error": error, "speed": 0, "conns": 0, "note": true })
        });
        let rows = self
            .items
            .iter_mut()
            .filter(|i| !i.d.lock().unwrap().view_only)
            .map(|i| {
                let d = i.d.lock().unwrap();
                let got = d.received();
                let dt = now.duration_since(i.last.1).as_secs_f64();
                if dt >= 0.25 {
                    i.speed = if d.status == Status::Running { got.saturating_sub(i.last.0) as f64 / dt } else { 0.0 };
                    i.last = (got, now);
                }
                serde_json::json!({
                    "id": d.id,
                    "name": d.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                    "received": got,
                    "total": d.total,
                    "status": d.status,
                    "error": d.error,
                    "speed": i.speed.round(),
                    "conns": d.parts.iter().filter(|p| !p.complete()).count(),
                })
            });
        serde_json::Value::from_iter(notes.chain(rows)).to_string()
    }
}

fn item(d: Download, tab: Option<TabId>) -> Item {
    let got = d.received();
    Item { d: Arc::new(Mutex::new(d)), stop: Arc::new(AtomicBool::new(false)), tab, last: (got, Instant::now()), speed: 0.0 }
}

fn spawn(it: &Item, proxy: EventLoopProxy<UserEvent>) {
    let (d, stop) = (it.d.clone(), it.stop.clone());
    std::thread::spawn(move || {
        let r = fetch::run(&d, &stop);
        let id = {
            let mut g = d.lock().unwrap();
            match &r {
                Ok(Outcome::Finished) if stop.load(Ordering::Relaxed) && !g.parts.iter().all(Part::complete) => g.status = Status::Paused,
                Ok(Outcome::Finished) => {
                    if !g.view_only {
                        mark_from_web(&g.path);
                    }
                    g.status = Status::Done;
                }
                Ok(Outcome::HandBack) => {}
                Err(_) if stop.load(Ordering::Relaxed) => g.status = Status::Paused,
                Err(e) => {
                    g.status = Status::Failed;
                    g.error = Some(e.clone());
                }
            }
            g.id
        };
        let _ = proxy.send_event(UserEvent::DownloadEnded(id, matches!(r, Ok(Outcome::HandBack))));
    });
}

/// The "came from the internet" mark browsers leave, so Windows and macOS check a program before it
/// first runs. Not for WebPad's own updates and video tools. Drives that can't hold it go without.
pub fn mark_from_web(path: &Path) {
    #[cfg(windows)]
    {
        let mut stream = path.as_os_str().to_owned();
        stream.push(":Zone.Identifier");
        let _ = std::fs::write(stream, "[ZoneTransfer]\r\nZoneId=3\r\n");
    }
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::ffi::OsStrExt;
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let mark = format!("0081;{now:08x};WebPad;");
        if let Ok(p) = std::ffi::CString::new(path.as_os_str().as_bytes()) {
            unsafe { libc::setxattr(p.as_ptr(), c"com.apple.quarantine".as_ptr(), mark.as_ptr().cast(), mark.len(), 0, 0) };
        }
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    let _ = path;
}

/// Opens the downloaded file, or its folder with the file selected.
pub fn open(path: &Path, reveal: bool) {
    #[cfg(target_os = "windows")]
    let r = if reveal {
        std::process::Command::new("explorer").arg(format!("/select,{}", path.display())).spawn()
    } else {
        std::process::Command::new("explorer").arg(path).spawn()
    };
    #[cfg(target_os = "macos")]
    let r = if reveal { std::process::Command::new("open").arg("-R").arg(path).spawn() } else { std::process::Command::new("open").arg(path).spawn() };
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let r = std::process::Command::new("xdg-open").arg(if reveal { path.parent().unwrap_or(path) } else { path }).spawn();
    if let Err(e) = r {
        eprintln!("webpad: could not open {}: {e}", path.display());
    }
}
