//! Commands the chrome UI posts over IPC, and the state it renders.
use crate::download::DownloadId;
use crate::session::{Edge, Material, PadId, Session, TabId};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize, Debug, PartialEq)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Command {
    AddPad { url: String },
    RemovePad { pad: PadId },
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
    /// From the address bar: a site or a search, loaded in `tab`.
    Navigate { tab: TabId, url: String },
    /// Ctrl+1..9 / Alt+1..9, like Chrome: 1-8 pick that one, 9 the last.
    SelectTabIndex { n: usize },
    SelectPadIndex { n: usize },
    SetShields { pad: PadId, on: bool },
    SetNotifications { pad: PadId, on: bool },
    ToggleStay,
    Tuck,
    SetEdge { edge: Edge },
    SetMaterial { material: Material },
    SetVerticalTabs { on: bool },
    SetOpenAtLogin { on: bool },
    SetOpacity { percent: u8 },
    PinTab { pad: PadId, tab: TabId, on: bool },
    /// `group: null` takes the tab out of its group.
    SetTabGroup { pad: PadId, tab: TabId, group: Option<String> },
    Back,
    Forward,
    Reload,
    Quit,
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

/// The object `window.render(state)` receives in chrome.html. `material` is the one actually applied.
pub fn ui_state_json(s: &Session, stay: bool, material: Material) -> String {
    let pads: Vec<_> = s
        .pads
        .iter()
        .map(|p| {
            let host = url::Url::parse(&p.home_url).ok().and_then(|u| u.host_str().map(str::to_string));
            json!({
                "id": p.id,
                "name": p.name,
                "home_url": p.home_url,
                "shields": p.shields,
                "notifications": p.notifications,
                "favicon": host.map(|h| format!("https://{h}/favicon.ico")),
                "tabs": p.tabs.iter().map(|t| json!({"id": t.id, "title": t.title, "url": t.url, "pinned": t.pinned, "group": t.group})).collect::<Vec<_>>(),
                "selected_tab": p.selected_tab,
            })
        })
        .collect();
    json!({ "pads": pads, "selected_pad": s.selected_pad, "stay": stay, "edge": s.settings.edge, "material": material, "vertical_tabs": s.settings.vertical_tabs, "open_at_login": s.settings.open_at_login, "opacity": s.settings.opacity }).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::{Edge, Session};

    #[test] fn parses_add_pad() { assert_eq!(parse(r#"{"cmd":"add_pad","url":"x.com"}"#), Some(Command::AddPad { url: "x.com".into() })); }
    #[test] fn parses_set_edge() {
        assert_eq!(parse(r#"{"cmd":"set_edge","edge":"left"}"#), Some(Command::SetEdge { edge: Edge::Left }));
        assert_eq!(parse(r#"{"cmd":"set_edge","edge":"bottom_right"}"#), Some(Command::SetEdge { edge: Edge::BottomRight }));
    }
    #[test] fn parses_set_material() {
        use crate::session::Material;
        assert_eq!(parse(r#"{"cmd":"set_material","material":"mica"}"#), Some(Command::SetMaterial { material: Material::Mica }));
        let v: serde_json::Value = serde_json::from_str(&ui_state_json(&Session::default(), false, Material::Plain)).unwrap();
        assert_eq!(v["material"], "plain", "the UI shows the material actually applied");
    }
    #[test] fn parses_navigate() {
        let id = uuid::Uuid::new_v4();
        assert_eq!(parse(&format!(r#"{{"cmd":"navigate","tab":"{id}","url":"x.com"}}"#)), Some(Command::Navigate { tab: id, url: "x.com".into() }));
    }
    #[test] fn parses_vertical_tabs() {
        assert_eq!(parse(r#"{"cmd":"set_vertical_tabs","on":true}"#), Some(Command::SetVerticalTabs { on: true }));
        assert_eq!(serde_json::from_str::<serde_json::Value>(&ui_state_json(&Session::default(), false, Material::Auto)).unwrap()["vertical_tabs"], false);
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
        let v: serde_json::Value = serde_json::from_str(&ui_state_json(&s, false, Material::Auto)).unwrap();
        assert_eq!(v["selected_pad"], p.to_string());
        assert_eq!(v["pads"][0]["favicon"], "https://x.com/favicon.ico");
        assert_eq!(v["pads"][0]["tabs"][0]["url"], "https://x.com/");
        assert_eq!(v["stay"], false);
        assert_eq!(v["edge"], "right");
    }
}
