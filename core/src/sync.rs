//! Syncing the whole app (pads, tabs, settings) between computers through a folder the user's cloud
//! drive already syncs (iCloud Drive, OneDrive, Dropbox). Sign-ins stay on each computer.
use crate::session::Session;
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
    for p in &mut c.pads {
        p.selected_tab = None;
        for t in &mut p.tabs {
            t.title.clear();
        }
    }
    let st = &mut c.settings;
    st.download_dir = None;
    st.sync_dir = None;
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

/// Keep a copy of this computer's setup before another computer's replaces unsaved changes.
pub fn backup(dir: &Path, s: &Session, now_ms: u64) -> std::io::Result<()> {
    std::fs::write(dir.join(format!("webpad-sync-conflict-{now_ms}.json")), serde_json::to_string_pretty(&Shared { saved_at: now_ms, session: s.clone() })?)
}

#[cfg(test)]
mod tests {
    use super::*;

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

    fn write_read(s: &Session) -> Session {
        let dir = std::env::temp_dir().join(format!("webpad-sync-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        write(&dir, s, 1).unwrap();
        let r = read(&dir).unwrap().session;
        std::fs::remove_dir_all(&dir).unwrap();
        r
    }
}
