//! Commands the chrome UI posts over IPC, and the state it renders.
use crate::session::{Edge, Material, PadId, Session, TabId};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize, Debug, PartialEq)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Command {
    AddPad { url: String },
    RemovePad { pad: PadId },
    MovePad { pad: PadId, to: usize },
    SelectPad { pad: PadId },
    NewTab { pad: PadId },
    CloseTab { pad: PadId, tab: TabId },
    SelectTab { pad: PadId, tab: TabId },
    /// From the address bar: a site or a search, loaded in `tab`.
    Navigate { tab: TabId, url: String },
    SetShields { pad: PadId, on: bool },
    SetNotifications { pad: PadId, on: bool },
    ToggleStay,
    Tuck,
    SetEdge { edge: Edge },
    SetMaterial { material: Material },
    Back,
    Forward,
    Reload,
    Quit,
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
                "tabs": p.tabs.iter().map(|t| json!({"id": t.id, "title": t.title, "url": t.url})).collect::<Vec<_>>(),
                "selected_tab": p.selected_tab,
            })
        })
        .collect();
    json!({ "pads": pads, "selected_pad": s.selected_pad, "stay": stay, "edge": s.settings.edge, "material": material }).to_string()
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
