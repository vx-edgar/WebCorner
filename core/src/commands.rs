//! Commands the chrome UI posts over IPC, and the state it renders.
use crate::download::DownloadId;
use crate::session::{Colors, Edge, MonitorId, PadId, Session, TabId, Theme};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize, Debug, PartialEq)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Command {
    AddPad { url: String },
    AddFavorite { url: String },
    RemoveFavorite { url: String },
    RemovePad { pad: PadId },
    RenamePad { pad: PadId, name: String },
    /// Blank: back to the app's own name.
    RenameTab { tab: TabId, name: String },
    MovePad { pad: PadId, to: usize },
    MoveTab { pad: PadId, tab: TabId, onto: TabId },
    DownloadPause { id: DownloadId },
    DownloadResume { id: DownloadId },
    /// Forget it; an unfinished file is deleted.
    DownloadRemove { id: DownloadId },
    DownloadOpen { id: DownloadId },
    DownloadShow { id: DownloadId },
    /// Save the PDF in the current tab somewhere the user picks.
    SavePdf,
    SelectPad { pad: PadId },
    NewTab { pad: PadId },
    CloseTab { pad: PadId, tab: TabId },
    SelectTab { pad: PadId, tab: TabId },
    CommsHome { pad: PadId },
    SplitAdd { pad: PadId, tab: TabId },
    SetSplitSizes { pad: PadId, sizes: Vec<f64> },
    SplitRemove { pad: PadId, tab: TabId },
    SplitClear { pad: PadId },
    SetSplitRows { pad: PadId, on: bool },
    /// From the address bar: a site or a search, loaded in `tab`.
    Navigate { tab: TabId, url: String },
    /// Ctrl+1..9 / Alt+1..9, like Chrome: 1-8 pick that one, 9 the last.
    SelectTabIndex { n: usize },
    SelectPadIndex { n: usize },
    /// Ctrl+T / Ctrl+W: in the current pad.
    NewActiveTab,
    CloseActiveTab,
    /// Ctrl+Z (when not typing) / Ctrl+Shift+T: bring back the last closed tab.
    ReopenClosedTab,
    /// Ctrl+H: unload the current tab.
    HibernateActiveTab,
    HibernateTab { pad: PadId, tab: TabId },
    SetShields { pad: PadId, on: bool },
    SetNotifications { pad: PadId, on: bool },
    ToggleStay,
    Tuck,
    /// Show the Home dashboard of every pad's tabs.
    Home,
    /// The Downloads page (in Home's place).
    ShowDownloads,
    /// From the Downloads page: a web link, magnet link or .torrent URL.
    AddDownload { url: String },
    /// Look for a video on the tab's page (answered with its qualities).
    FindVideo { tab: TabId },
    /// Download the video on `url`, up to `height` lines (0 = best).
    GrabVideo { url: String, height: u32 },
    /// Pick a .torrent file on disk.
    OpenTorrentFile,
    /// Where new downloads go.
    ChooseDownloadFolder,
    SetEdge { edge: Edge },
    SetMonitor { monitor: MonitorId },
    SetDetached { on: bool },
    SetTheme { theme: Theme },
    SetColors { colors: Colors },
    /// Another account of the messenger at `url`, in the Comms pad.
    AddAccount { pad: PadId, url: String },
    SetVerticalTabs { on: bool },
    SetCommsPill { on: bool },
    SetPadsPill { on: bool },
    SetDock { on: bool },
    SetColorIcons { on: bool },
    SetTabsCollapsed { on: bool },
    SetOpenAtLogin { on: bool },
    SetBetas { on: bool },
    /// For the light theme or the dark one: each has its own.
    SetSeeThrough { percent: u8, light: bool },
    ChooseSyncFolder,
    StopSync,
    /// Home's "Pick up from": open what that computer has open.
    PickUp { device: String },
    PinPad { pad: PadId, on: bool },
    SetDeviceName { name: String },
    PinTab { pad: PadId, tab: TabId, on: bool },
    /// `group: null` takes the tab out of its group.
    SetTabGroup { pad: PadId, tab: TabId, group: Option<String> },
    Back,
    Forward,
    Reload,
    /// The open tab's page in the computer's default browser.
    OpenInBrowser,
    Quit,
    /// Download the newer WebPad found by the update check and install it.
    InstallUpdate,
    /// The "Check for updates" button.
    CheckUpdates,
}

/// Chrome's page zoom levels.
const ZOOM_LEVELS: [f64; 17] = [0.25, 0.33, 0.5, 0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0, 4.0, 5.0];

/// Next zoom level from `cur`: `dir` > 0 in, < 0 out, 0 back to 100%.
pub fn zoom_step(cur: f64, dir: i32) -> f64 {
    match dir.signum() {
        1 => ZOOM_LEVELS.iter().copied().find(|&z| z > cur + 1e-6).unwrap_or(5.0),
        -1 => ZOOM_LEVELS.iter().rev().copied().find(|&z| z < cur - 1e-6).unwrap_or(0.25),
        _ => 1.0,
    }
}

/// The command for a keyboard shortcut, as IPC JSON: Ctrl+1..9 tab, Alt+1..9 pad, Ctrl+T new tab,
/// Ctrl+W close tab. `key` is the key's letter or digit ('T', '3'); `ctrl` means Cmd too on macOS.
pub fn shortcut(key: char, ctrl: bool, alt: bool, shift: bool) -> Option<String> {
    if shift {
        return (ctrl && !alt && key.eq_ignore_ascii_case(&'t')).then(|| json!({"cmd": "reopen_closed_tab"}).to_string());
    }
    let cmd = match (key.to_ascii_uppercase(), ctrl, alt) {
        ('Z', true, false) => json!({"cmd": "reopen_closed_tab"}),
        (d @ '1'..='9', true, false) => json!({"cmd": "select_tab_index", "n": d as usize - '0' as usize}),
        (d @ '1'..='9', false, true) => json!({"cmd": "select_pad_index", "n": d as usize - '0' as usize}),
        ('T', true, false) => json!({"cmd": "new_active_tab"}),
        ('W', true, false) => json!({"cmd": "close_active_tab"}),
        ('H', true, false) => json!({"cmd": "hibernate_active_tab"}),
        _ => return None,
    };
    Some(cmd.to_string())
}

/// Chrome's number keys: 1..=8 the nth item, 9 the last.
pub fn nth_index(n: usize, len: usize) -> Option<usize> {
    match n {
        1..=8 if n <= len => Some(n - 1),
        9 if len > 0 => Some(len - 1),
        _ => None,
    }
}

pub fn parse(json: &str) -> Option<Command> {
    serde_json::from_str(json).ok()
}

/// The object `window.render(state)` receives in chrome.html. `glass`: the system could put glass behind it.
pub fn ui_state_json(s: &Session, stay: bool, glass: bool) -> String {
    let pads: Vec<_> = s
        .pads
        .iter()
        .map(|p| {
            let host = url::Url::parse(&p.home_url).ok().and_then(|u| u.host_str().map(str::to_string));
            let icon = |url: &str| {
                let u = url::Url::parse(url).ok().filter(|u| matches!(u.scheme(), "http" | "https"))?;
                Some(format!("https://{}/favicon.ico", u.host_str()?))
            };
            // Facebook's chats page is Comms' Messenger app: counted apart from the rest of Facebook.
            let host_of = |u: &str| url::Url::parse(u).ok().and_then(|u| u.host_str().map(|h| if u.path().starts_with("/messages") { format!("{h}/messages") } else { h.to_string() }));
            // "WhatsApp 2": numbered only when an app has more than one account tab.
            let account_no = |i: usize| {
                let h = host_of(&p.tabs[i].url)?;
                let h = Some(h);
                let same = |t: &&crate::session::Tab| host_of(&t.url) == h;
                (p.comms && p.tabs.iter().filter(same).count() > 1).then(|| p.tabs[..i].iter().filter(same).count() + 1)
            };
            json!({
                "id": p.id,
                "name": p.name,
                "home_url": p.home_url,
                "shields": p.shields,
                "notifications": p.notifications,
                // The pad shows its last opened tab's site, falling back to its home site.
                "favicon": p.selected_tab.and_then(|id| p.tabs.iter().find(|t| t.id == id)).and_then(|t| icon(&t.url)).or_else(|| host.map(|h| format!("https://{h}/favicon.ico"))),
                "tabs": p.tabs.iter().enumerate().map(|(i, t)| json!({"account_no": account_no(i), "account": t.account.is_some(), "label": t.label, "id": t.id, "title": t.title, "url": t.url, "pinned": t.pinned, "group": t.group, "asleep": t.asleep, "attention": t.attention, "favicon": icon(&t.url), "unread": crate::session::unread(&t.title)})).collect::<Vec<_>>(),
                "comms": p.comms,
                "pdf": p.id == crate::session::PDF_PAD,
                "pinned": !p.pinned_tabs.is_empty(),
                "locked": p.pinned_tabs.iter().map(|(t, _)| t).collect::<Vec<_>>(),
                "panes": p.panes(),
                "split_rows": p.split_rows,
                "split_sizes": p.split_sizes,
                "unread": p.tabs.iter().map(|t| crate::session::unread(&t.title)).sum::<u32>(),
                "selected_tab": p.selected_tab,
            })
        })
        .collect();
    json!({ "pads": pads, "favorites": s.favorites, "selected_pad": s.selected_pad, "stay": stay, "edge": s.settings.edge, "detached": s.settings.detached, "monitor_chosen": s.settings.monitor.is_some(), "glass": glass, "theme": s.settings.theme, "colors": s.settings.colors, "vertical_tabs": s.settings.vertical_tabs, "tabs_collapsed": s.settings.tabs_collapsed, "open_at_login": s.settings.open_at_login, "betas": s.settings.betas, "see_through": s.settings.see_through(false), "see_through_light": s.settings.see_through(true), "see_through_max": crate::session::MAX_SEE_THROUGH, "comms_pill": s.settings.comms_pill, "pads_pill": s.settings.pads_pill, "dock": s.settings.dock, "color_icons": s.settings.color_icons, "home": s.home, "home_view": if s.home_downloads { "downloads" } else { "home" }, "download_dir": s.settings.download_dir.as_ref().map(|d| d.display().to_string()), "device_name": s.settings.device_name, "sync": s.settings.sync_dir.as_ref().map(|d| d.file_name().map_or_else(|| d.display().to_string(), |n| n.to_string_lossy().into_owned())) }).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::{Edge, Session};

    #[test] fn parses_add_pad() { assert_eq!(parse(r#"{"cmd":"add_pad","url":"x.com"}"#), Some(Command::AddPad { url: "x.com".into() })); }
    #[test] fn parses_set_monitor() {
        let monitor = MonitorId { name: r"\\?\DISPLAY#DEL#5".into(), x: -1920, y: 0 };
        let sent = json!({"cmd": "set_monitor", "monitor": monitor}).to_string();
        assert_eq!(parse(&sent), Some(Command::SetMonitor { monitor }));
    }
    #[test] fn parses_set_edge() {
        assert_eq!(parse(r#"{"cmd":"set_edge","edge":"left"}"#), Some(Command::SetEdge { edge: Edge::Left }));
        assert_eq!(parse(r#"{"cmd":"set_edge","edge":"bottom_right"}"#), Some(Command::SetEdge { edge: Edge::BottomRight }));
    }
    #[test] fn parses_look() {
        assert_eq!(parse(r#"{"cmd":"set_see_through","percent":50,"light":true}"#), Some(Command::SetSeeThrough { percent: 50, light: true }));
        let v: serde_json::Value = serde_json::from_str(&ui_state_json(&Session::default(), false, false)).unwrap();
        assert_eq!(v["glass"], false);
        assert_eq!(v["theme"], "system");
        let c = Colors { accent: Some("#ff0000".into()), mine: Some("red');alert(1)//".into()), theirs: None }.clean();
        assert_eq!((c.accent.as_deref(), c.mine.as_deref()), (Some("#ff0000"), None), "only #rrggbb reaches page scripts");
        let js = crate::session::Settings { colors: c, ..Default::default() }.page_js();
        assert!(js.contains("setProperty('--wp-accent','#ff0000')") && js.contains("removeProperty('--wp-out')"));
        let (pd, tb) = (uuid::Uuid::from_u128(2), uuid::Uuid::from_u128(6));
        assert_eq!(parse(&format!(r#"{{"cmd":"split_add","pad":"{pd}","tab":"{tb}"}}"#)), Some(Command::SplitAdd { pad: pd, tab: tb }));
        let mut s = Session::default();
        s.ensure_comms();
        let c = s.pads[0].id;
        s.add_account(c, "https://web.whatsapp.com/");
        let v: serde_json::Value = serde_json::from_str(&ui_state_json(&s, false, true)).unwrap();
        let tabs = &v["pads"][0]["tabs"];
        assert_eq!((tabs[0]["account_no"].clone(), tabs[1]["account_no"].clone(), tabs[2]["account_no"].clone()), (1.into(), 2.into(), serde_json::Value::Null));
        assert_eq!(parse(r#"{"cmd":"set_theme","theme":"light"}"#), Some(Command::SetTheme { theme: crate::session::Theme::Light }));
    }
    #[test] fn parses_navigate() {
        let id = uuid::Uuid::new_v4();
        assert_eq!(parse(&format!(r#"{{"cmd":"navigate","tab":"{id}","url":"x.com"}}"#)), Some(Command::Navigate { tab: id, url: "x.com".into() }));
    }
    #[test] fn parses_open_in_browser() { assert_eq!(parse(r#"{"cmd":"open_in_browser"}"#), Some(Command::OpenInBrowser)); }
    #[test] fn parses_vertical_tabs() {
        assert_eq!(parse(r#"{"cmd":"set_vertical_tabs","on":true}"#), Some(Command::SetVerticalTabs { on: true }));
        assert_eq!(serde_json::from_str::<serde_json::Value>(&ui_state_json(&Session::default(), false, true)).unwrap()["vertical_tabs"], false);
    }
    #[test] fn parses_pin_and_group() {
        let (p, t) = (uuid::Uuid::new_v4(), uuid::Uuid::new_v4());
        assert_eq!(parse(&format!(r#"{{"cmd":"pin_tab","pad":"{p}","tab":"{t}","on":true}}"#)), Some(Command::PinTab { pad: p, tab: t, on: true }));
        assert_eq!(parse(&format!(r#"{{"cmd":"set_tab_group","pad":"{p}","tab":"{t}","group":null}}"#)), Some(Command::SetTabGroup { pad: p, tab: t, group: None }));
    }
    #[test] fn zoom_steps_like_chrome() {
        assert_eq!(zoom_step(1.0, 1), 1.1);
        assert_eq!(zoom_step(1.0, -1), 0.9);
        assert_eq!(zoom_step(5.0, 1), 5.0);
        assert_eq!(zoom_step(0.25, -1), 0.25);
        assert_eq!(zoom_step(1.3, -1), 1.25);
        assert_eq!(zoom_step(2.5, 0), 1.0);
    }
    #[test] fn shortcuts() {
        let c = |k, ctrl, alt, shift| shortcut(k, ctrl, alt, shift).and_then(|j| parse(&j));
        assert_eq!(c('3', true, false, false), Some(Command::SelectTabIndex { n: 3 }));
        assert_eq!(c('9', false, true, false), Some(Command::SelectPadIndex { n: 9 }));
        assert_eq!(c('t', true, false, false), Some(Command::NewActiveTab));
        assert_eq!(c('W', true, false, false), Some(Command::CloseActiveTab));
        assert_eq!(c('h', true, false, false), Some(Command::HibernateActiveTab));
        assert_eq!(c('3', true, true, false), None, "Ctrl+Alt is AltGr: types characters");
        assert_eq!(c('3', false, false, true), None);
        assert_eq!(c('z', true, false, false), Some(Command::ReopenClosedTab));
        assert_eq!(c('T', true, false, true), Some(Command::ReopenClosedTab));
        assert_eq!(c('3', false, false, false), None);
        assert_eq!(c('0', true, false, false), None, "Ctrl+0 is zoom reset");
    }
    #[test] fn number_keys_like_chrome() {
        assert_eq!(nth_index(1, 3), Some(0));
        assert_eq!(nth_index(3, 3), Some(2));
        assert_eq!(nth_index(4, 3), None);
        assert_eq!(nth_index(9, 3), Some(2));
        assert_eq!(nth_index(9, 0), None);
        assert_eq!(nth_index(0, 3), None);
        assert_eq!(parse(r#"{"cmd":"select_pad_index","n":2}"#), Some(Command::SelectPadIndex { n: 2 }));
    }
    #[test] fn parses_tuck_and_stay() {
        assert_eq!(parse(r#"{"cmd":"tuck"}"#), Some(Command::Tuck));
        assert_eq!(parse(r#"{"cmd":"toggle_stay"}"#), Some(Command::ToggleStay));
    }
    #[test] fn parses_ids() {
        let id = uuid::Uuid::new_v4();
        assert_eq!(parse(&format!(r#"{{"cmd":"move_pad","pad":"{id}","to":2}}"#)), Some(Command::MovePad { pad: id, to: 2 }));
        assert_eq!(parse(r#"{"cmd":"select_pad","pad":"nope"}"#), None);
    }
    #[test] fn rejects_unknown_and_garbage() {
        assert_eq!(parse(r#"{"cmd":"rm_rf"}"#), None);
        assert_eq!(parse("nope"), None);
    }
    #[test] fn ui_state_has_pads_and_selection() {
        let mut s = Session::default();
        let p = s.add_pad("x.com").unwrap();
        let v: serde_json::Value = serde_json::from_str(&ui_state_json(&s, false, true)).unwrap();
        assert_eq!(v["selected_pad"], p.to_string());
        assert_eq!(v["pads"][0]["favicon"], "https://x.com/favicon.ico");
        assert_eq!(v["pads"][0]["tabs"][0]["url"], "https://x.com/");
        assert_eq!(v["stay"], false);
        let t = s.pads[0].tabs[0].id;
        s.pads[0].tabs[0].url = "https://news.example.org/a".into();
        s.pads[0].selected_tab = Some(t);
        let v: serde_json::Value = serde_json::from_str(&ui_state_json(&s, false, true)).unwrap();
        assert_eq!(v["pads"][0]["favicon"], "https://news.example.org/favicon.ico", "pad icon follows its last opened tab");
        assert_eq!(v["edge"], "right");
    }
}
