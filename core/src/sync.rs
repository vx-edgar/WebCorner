//! Syncing the whole app (pads, tabs, settings) between computers through a folder the user's cloud
//! drive already syncs (iCloud Drive, OneDrive, Dropbox). Sign-ins stay on each computer.
use crate::session::{PadId, Session, TabId, PDF_PAD};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;

pub const FILE: &str = "webpad-sync.json";

#[derive(Serialize, Deserialize)]
pub struct Shared {
    /// Milliseconds since 1970, for people reading the file.
    pub saved_at: u64,
    pub session: Session,
}

/// What other computers get: no page titles, selections or this computer's own settings, so those
/// changing (an unread count in a title, switching tabs) doesn't send a new copy.
pub fn shared_view(s: &Session) -> Session {
    let mut c = s.clone();
    c.selected_pad = None;
    c.pads.retain(|p| p.id != PDF_PAD); // its files are only on this computer
    for p in &mut c.pads {
        p.selected_tab = None;
        for t in &mut p.tabs {
            t.title.clear();
        }
    }
    let st = &mut c.settings;
    st.download_dir = None;
    st.sync_dir = None;
    st.monitor = None;
    st.detached = false;
    st.float_at = None;
    st.device_id.clear();
    st.device_name.clear();
    st.open_at_login = true;
    st.betas = false;
    c
}

/// Compare with this to know whether anything worth syncing changed.
pub fn fingerprint(s: &Session) -> String {
    serde_json::to_string(&shared_view(s)).unwrap_or_default()
}

/// Take another computer's pads, tabs and settings, keeping this computer's own: titles, selections,
/// download folder, sync folder, monitor, detached place, open-at-login and betas, what's showing (Home, Downloads), closed
/// tabs, and which tabs sleep or have news.
pub fn adopt(local: &mut Session, remote: Session) {
    let tabs: HashMap<_, _> = local.pads.iter().flat_map(|p| &p.tabs).map(|t| (t.id, (t.title.clone(), t.asleep, t.attention))).collect();
    let picks: HashMap<_, _> = local.pads.iter().map(|p| (p.id, p.selected_tab)).collect();
    let mut s = remote;
    s.pads.retain(|p| p.id != PDF_PAD);
    let pdfs = local.pads.iter().find(|p| p.id == PDF_PAD).cloned();
    if let Some(pdfs) = &pdfs {
        // Moved into the PDF pad here (`gather_pdfs`), still in its old pad there.
        for p in &mut s.pads {
            p.tabs.retain(|t| !pdfs.tabs.iter().any(|x| x.id == t.id));
        }
        s.pads.retain(|p| !(p.links && p.tabs.is_empty()));
    }
    s.pads.extend(pdfs);
    for p in &mut s.pads {
        p.selected_tab = match picks.get(&p.id) {
            Some(Some(t)) if p.tabs.iter().any(|x| x.id == *t) => Some(*t),
            Some(None) if p.comms => None, // on its dashboard
            _ if p.comms => None,
            _ => p.tabs.first().map(|t| t.id),
        };
        for t in &mut p.tabs {
            if let Some((title, asleep, attention)) = tabs.get(&t.id) {
                (t.title, t.asleep, t.attention) = (title.clone(), *asleep, *attention);
            }
        }
    }
    s.selected_pad = local.selected_pad.filter(|id| s.pads.iter().any(|p| p.id == *id)).or(s.pads.first().map(|p| p.id));
    let mine = &local.settings;
    s.settings.download_dir = mine.download_dir.clone();
    s.settings.sync_dir = mine.sync_dir.clone();
    s.settings.monitor = mine.monitor.clone();
    s.settings.detached = mine.detached;
    s.settings.float_at = mine.float_at;
    s.settings.device_id = mine.device_id.clone();
    s.settings.device_name = mine.device_name.clone();
    s.settings.open_at_login = mine.open_at_login;
    s.settings.betas = mine.betas;
    (s.home, s.home_downloads, s.closed) = (local.home, local.home_downloads, std::mem::take(&mut local.closed));
    s.ensure_comms();
    *local = s;
}

pub fn read(dir: &Path) -> Option<Shared> {
    serde_json::from_str(&std::fs::read_to_string(dir.join(FILE)).ok()?).ok()
}

/// Write through a temporary file, so the cloud drive never uploads half a file.
pub fn write(dir: &Path, s: &Session, now_ms: u64) -> std::io::Result<()> {
    let json = serde_json::to_string_pretty(&Shared { saved_at: now_ms, session: shared_view(s) })?;
    let tmp = dir.join(format!("{FILE}.tmp"));
    std::fs::write(&tmp, json)?;
    std::fs::rename(&tmp, dir.join(FILE))
}

/// Where one computer is (its open pad and tab), so the others can pick up there. Pads and tabs
/// themselves are already the same everywhere; this is the part `shared_view` leaves out.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub saved_at: u64,
    pub pad: Option<PadId>,
    pub tab: Option<TabId>,
    pub title: String,
    pub url: String,
    /// When the user last did something in WebPad there. 0 = a version before 0.1.28, which doesn't say.
    pub used_at: u64,
    /// Its Home is showing.
    pub home: bool,
    /// The tab each pad is on.
    pub tabs: Vec<(PadId, TabId)>,
    /// How far down the open page, and into its video.
    pub place: Option<Place>,
}

/// Where the user is on a page (place.js).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct Place {
    pub url: String,
    /// Pixels scrolled, in the page or in the element `el` (a CSS path).
    pub y: f64,
    pub el: String,
    /// Seconds into the video, and its length.
    pub t: f64,
    pub d: f64,
}

/// The other computer to pick up from by itself: the one used last, if that was after this one.
pub fn newer(others: &[Device], used_at: u64) -> Option<&Device> {
    others.iter().filter(|d| d.used_at > used_at).max_by_key(|d| d.used_at)
}

/// Open what another computer has open. False, and nothing changed, if there's nothing to open or
/// its tab hasn't come through the sync folder yet.
pub fn pick_up(s: &mut Session, d: &Device) -> bool {
    let has = |s: &Session, pad: PadId, tab: TabId| s.pads.iter().any(|p| p.id == pad && p.tabs.iter().any(|t| t.id == tab));
    match (d.pad, d.tab) {
        (Some(p), Some(t)) if !has(s, p, t) => return false,
        (Some(p), None) if !s.pads.iter().any(|x| x.id == p) => return false,
        (None, _) if !d.home => return false,
        _ => {}
    }
    for (pad, tab) in &d.tabs {
        if let Some(p) = s.pads.iter_mut().find(|p| p.id == *pad) {
            if let Some(t) = p.tabs.iter_mut().find(|t| t.id == *tab) {
                t.asleep = false;
                p.selected_tab = Some(*tab);
            }
        }
    }
    if let Some(pad) = d.pad {
        s.select_pad(pad);
        match d.tab {
            Some(tab) => {
                s.select_tab(pad, tab);
                if d.url.starts_with("https://") || d.url.starts_with("http://") {
                    s.set_tab_url(tab, &d.url);
                }
            }
            None => s.show_comms_home(pad),
        }
    }
    (s.home, s.home_downloads) = (d.home, false);
    true
}

const DEVICE_PREFIX: &str = "webpad-device-";

pub fn here(s: &Session, now_ms: u64) -> Device {
    let pad = s.selected_pad.filter(|id| *id != PDF_PAD).and_then(|id| s.pads.iter().find(|p| p.id == id));
    let tab = pad.and_then(|p| p.selected_tab.and_then(|t| p.tabs.iter().find(|x| x.id == t)));
    Device {
        id: s.settings.device_id.clone(),
        name: s.settings.device_name.clone(),
        saved_at: now_ms,
        pad: pad.map(|p| p.id),
        tab: tab.map(|t| t.id),
        title: tab.map(|t| t.title.clone()).or(pad.map(|p| p.name.clone())).unwrap_or_default(),
        url: tab.map(|t| t.url.clone()).unwrap_or_default(),
        home: s.home,
        tabs: s.pads.iter().filter(|p| p.id != PDF_PAD).filter_map(|p| Some((p.id, p.selected_tab?))).collect(),
        ..Default::default()
    }
}

/// The part of `here` that, when it changes, is worth writing again (not the time).
pub fn device_fingerprint(d: &Device) -> String {
    serde_json::to_string(&Device { saved_at: 0, ..d.clone() }).unwrap_or_default()
}

pub fn write_device(dir: &Path, d: &Device) -> std::io::Result<()> {
    let name = format!("{DEVICE_PREFIX}{}.json", d.id);
    let tmp = dir.join(format!("{name}.tmp"));
    std::fs::write(&tmp, serde_json::to_string_pretty(d)?)?;
    std::fs::rename(&tmp, dir.join(name))
}

/// This computer's own file, from its last run.
pub fn read_device(dir: &Path, id: &str) -> Option<Device> {
    serde_json::from_str(&std::fs::read_to_string(dir.join(format!("{DEVICE_PREFIX}{id}.json"))).ok()?).ok()
}

/// The other computers syncing through `dir`, most recently active first.
pub fn others(dir: &Path, my_id: &str) -> Vec<Device> {
    let mut v: Vec<Device> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_str().is_some_and(|n| n.starts_with(DEVICE_PREFIX) && n.ends_with(".json")))
        .filter_map(|e| serde_json::from_str::<Device>(&std::fs::read_to_string(e.path()).ok()?).ok())
        .filter(|d| !d.id.is_empty() && d.id != my_id)
        .collect();
    v.sort_by_key(|d| std::cmp::Reverse(d.saved_at));
    v
}

/// Keep a copy of this computer's setup before another computer's replaces unsaved changes.
pub fn backup(dir: &Path, s: &Session, now_ms: u64) -> std::io::Result<()> {
    std::fs::write(dir.join(format!("webpad-sync-conflict-{now_ms}.json")), serde_json::to_string_pretty(&Shared { saved_at: now_ms, session: s.clone() })?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pdf_moved_to_the_pdf_pad_does_not_come_back_twice() {
        let mut a = Session::default();
        a.ensure_comms();
        let links = a.links_pad();
        a.pads.iter_mut().find(|p| p.id == links).unwrap().tabs.push(crate::session::new_tab_at("file:///tmp/1.pdf".into()));
        let old = a.clone();
        a.gather_pdfs();
        adopt(&mut a, old);
        assert_eq!(a.pads.iter().flat_map(|p| &p.tabs).filter(|t| t.url.ends_with(".pdf")).count(), 1);
        assert!(!a.pads.iter().any(|p| p.links));
    }

    #[test]
    fn titles_and_selection_dont_count_as_changes() {
        let mut s = Session::default();
        let pad = s.add_pad("example.com").unwrap();
        let before = fingerprint(&s);
        s.pads[0].tabs[0].title = "(3) Inbox".into();
        s.select_pad(pad);
        s.settings.download_dir = Some("/tmp".into());
        s.settings.monitor = Some(Default::default());
        s.settings.detached = true;
        s.settings.betas = true;
        s.settings.float_at = Some((10, 20));
        assert_eq!(fingerprint(&s), before);
        s.settings.see_through = 50;
        assert_ne!(fingerprint(&s), before);
    }

    #[test]
    fn adopt_takes_pads_and_settings_but_keeps_local_ones() {
        let mut win = Session::default();
        win.ensure_comms();
        win.add_pad("github.com");
        win.settings.vertical_tabs = true;
        win.settings.monitor = Some(Default::default());
        let mut mac = Session::default();
        mac.settings.download_dir = Some("/Users/e/Downloads".into());
        mac.settings.open_at_login = false;
        mac.settings.betas = true;
        mac.settings.detached = true;
        mac.settings.float_at = Some((10, 20));
        adopt(&mut mac, write_read(&win));
        assert_eq!(mac.pads.len(), 2);
        assert_eq!(mac.pads.iter().filter(|p| p.comms).count(), 1);
        assert!(mac.settings.vertical_tabs);
        assert_eq!(mac.settings.download_dir, Some("/Users/e/Downloads".into()));
        assert!(!mac.settings.open_at_login && mac.settings.betas);
        assert_eq!(mac.settings.monitor, None);
        assert_eq!((mac.settings.detached, mac.settings.float_at), (true, Some((10, 20))));
        assert!(mac.selected_pad.is_some() && mac.pads.iter().all(|p| p.selected_tab.is_some() != p.comms));
    }

    #[test]
    fn adopt_keeps_what_this_computer_shows() {
        let mut a = Session::default();
        let pad = a.add_pad("example.com").unwrap();
        let tab = a.new_tab(pad, "example.com/2").unwrap();
        a.close_tab(pad, tab);
        let t = &mut a.pads[0].tabs[0];
        (t.title, t.asleep, t.attention) = ("(2) Mail".into(), true, true);
        (a.home, a.home_downloads) = (true, true);
        let remote = write_read(&a);
        adopt(&mut a, remote);
        assert!(a.home && a.home_downloads && a.closed.len() == 1);
        let pad = a.pads.iter().find(|p| !p.comms).unwrap();
        assert_eq!(pad.tabs[0].title, "(2) Mail");
        assert!(pad.tabs[0].asleep && pad.tabs[0].attention);
    }

    #[test]
    fn devices_list_the_others_newest_first() {
        let dir = std::env::temp_dir().join(format!("webpad-dev-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut s = Session::default();
        s.add_pad("example.com");
        s.pads[0].tabs[0].title = "Example".into();
        for (id, name, t) in [("mac", "MacBook", 5), ("pc", "Office PC", 9), ("me", "This", 7)] {
            s.settings.device_id = id.into();
            s.settings.device_name = name.into();
            write_device(&dir, &here(&s, t)).unwrap();
        }
        let o = others(&dir, "me");
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(o.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(), ["Office PC", "MacBook"]);
        assert_eq!((o[0].title.as_str(), o[0].tab), ("Example", s.pads[0].selected_tab));
        assert!(fingerprint(&s).contains("\"device_name\":\"\""), "names stay on each computer");
    }

    #[test]
    fn picks_up_the_other_computers_pad_tab_and_address() {
        let mut mac = Session::default();
        mac.ensure_comms();
        let a = mac.add_pad("a.com").unwrap();
        let b = mac.add_pad("b.com").unwrap();
        let b2 = mac.new_tab(b, "b.com/two").unwrap();
        let mut win = Session::default();
        adopt(&mut win, write_read(&mac));
        win.select_pad(a);
        mac.select_pad(b);
        let d = Device { used_at: 9, ..here(&mac, 9) };
        assert!(newer(std::slice::from_ref(&d), 9).is_none() && newer(std::slice::from_ref(&d), 8).is_some());
        assert!(pick_up(&mut win, &Device { url: "https://b.com/three".into(), ..d.clone() }));
        assert_eq!(win.active_tab(), Some((b, b2)));
        assert_eq!(win.pads.iter().flat_map(|p| &p.tabs).find(|t| t.id == b2).unwrap().url, "https://b.com/three");
        // A tab opened a moment ago whose sync file is still on its way: wait, unchanged.
        mac.new_tab(b, "b.com/new");
        let before = win.clone();
        assert!(!pick_up(&mut win, &here(&mac, 10)));
        assert_eq!(win, before);
        mac.home = true;
        adopt(&mut win, write_read(&mac));
        assert!(pick_up(&mut win, &here(&mac, 11)) && win.home);
    }

    fn write_read(s: &Session) -> Session {
        let dir = std::env::temp_dir().join(format!("webpad-sync-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        write(&dir, s, 1).unwrap();
        let r = read(&dir).unwrap().session;
        std::fs::remove_dir_all(&dir).unwrap();
        r
    }
}
