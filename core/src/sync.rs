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
    st.device_id.clear();
    st.device_name.clear();
    st.open_at_login = true;
    st.material = Default::default();
    c
}

/// Compare with this to know whether anything worth syncing changed.
pub fn fingerprint(s: &Session) -> String {
    serde_json::to_string(&shared_view(s)).unwrap_or_default()
}

/// Take another computer's pads, tabs and settings, keeping this computer's own: titles, selections,
/// download folder, sync folder, open-at-login and window material.
pub fn adopt(local: &mut Session, remote: Session) {
    let titles: HashMap<_, _> = local.pads.iter().flat_map(|p| &p.tabs).map(|t| (t.id, t.title.clone())).collect();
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
            if let Some(title) = titles.get(&t.id) {
                t.title = title.clone();
            }
        }
    }
    s.selected_pad = local.selected_pad.filter(|id| s.pads.iter().any(|p| p.id == *id)).or(s.pads.first().map(|p| p.id));
    let mine = &local.settings;
    s.settings.download_dir = mine.download_dir.clone();
    s.settings.sync_dir = mine.sync_dir.clone();
    s.settings.device_id = mine.device_id.clone();
    s.settings.device_name = mine.device_name.clone();
    s.settings.open_at_login = mine.open_at_login;
    s.settings.material = mine.material;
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
        assert_eq!(fingerprint(&s), before);
        s.settings.opacity = 80;
        assert_ne!(fingerprint(&s), before);
    }

    #[test]
    fn adopt_takes_pads_and_settings_but_keeps_local_ones() {
        let mut win = Session::default();
        win.ensure_comms();
        win.add_pad("github.com");
        win.settings.vertical_tabs = true;
        let mut mac = Session::default();
        mac.settings.download_dir = Some("/Users/e/Downloads".into());
        mac.settings.open_at_login = false;
        adopt(&mut mac, write_read(&win));
        assert_eq!(mac.pads.len(), 2);
        assert_eq!(mac.pads.iter().filter(|p| p.comms).count(), 1);
        assert!(mac.settings.vertical_tabs);
        assert_eq!(mac.settings.download_dir, Some("/Users/e/Downloads".into()));
        assert!(!mac.settings.open_at_login);
        assert!(mac.selected_pad.is_some() && mac.pads.iter().all(|p| p.selected_tab.is_some() != p.comms));
    }

    #[test]
    fn adopt_keeps_local_titles_for_the_same_tabs() {
        let mut a = Session::default();
        a.add_pad("example.com");
        a.pads[0].tabs[0].title = "(2) Mail".into();
        let remote = write_read(&a);
        adopt(&mut a, remote);
        let pad = a.pads.iter().find(|p| !p.comms).unwrap();
        assert_eq!(pad.tabs[0].title, "(2) Mail");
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

    fn write_read(s: &Session) -> Session {
        let dir = std::env::temp_dir().join(format!("webpad-sync-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        write(&dir, s, 1).unwrap();
        let r = read(&dir).unwrap().session;
        std::fs::remove_dir_all(&dir).unwrap();
        r
    }
}
