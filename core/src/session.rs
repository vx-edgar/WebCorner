//! Session model: pads, tabs, settings, and their file on disk.
use serde::{Deserialize, Serialize};
use std::path::Path;

pub type PadId = uuid::Uuid;
pub type TabId = uuid::Uuid;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Edge {
    Left,
    Top,
    Bottom,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    #[default]
    #[serde(other)] // unknown values from a newer build; must stay last
    Right,
}

impl Edge {
    /// The pad strip sits on this side of the panel; top and bottom panels keep it on the right.
    pub fn strip_left(self) -> bool {
        matches!(self, Edge::Left | Edge::TopLeft | Edge::BottomLeft)
    }
}

/// The clearest the panel gets, in percent. The Mac keeps the 35% dark layer Apple asks for under clear glass;
/// Windows' Acrylic brings a dark layer of its own.
pub const MAX_SEE_THROUGH: u8 = if cfg!(target_os = "macos") { 65 } else { 75 };

/// Light or dark for the whole app; pages see it as `prefers-color-scheme`, so sites with a dark mode show it.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    Dark,
    Light,
    #[default]
    #[serde(other)] // unknown values from a newer build; must stay last
    System,
}

/// The user's own colors: the accent (app and chats) and the chat bubbles. `None` keeps the built-in color.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
#[serde(default)]
pub struct Colors {
    pub accent: Option<String>,
    pub mine: Option<String>,
    pub theirs: Option<String>,
}

impl Colors {
    /// Keep only "#rrggbb" values: they are written into page scripts and styles.
    pub fn clean(self) -> Self {
        let ok = |c: Option<String>| c.filter(|c| c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|h| h.is_ascii_hexdigit()));
        Colors { accent: ok(self.accent), mine: ok(self.mine), theirs: ok(self.theirs) }
    }

    /// Script that puts the colors and the See-through setting on a Comms page (glass.js reads --wp-accent,
    /// --wp-out, --wp-in, --wp-tint and --wp-tint-light).
    fn page_js(&self, tint: f64, tint_light: f64) -> String {
        let c = self.clone().clean();
        let set = |name: &str, v: &Option<String>| match v {
            Some(v) => format!("s.setProperty('{name}','{v}');"),
            None => format!("s.removeProperty('{name}');"),
        };
        format!(
            "(function a(){{const e=document.documentElement;if(!e){{document.addEventListener('readystatechange',a,{{once:true}});return}}const s=e.style;s.setProperty('--wp-tint','{tint:.2}');s.setProperty('--wp-tint-light','{tint_light:.2}');{}{}{}}})();",
            set("--wp-accent", &c.accent),
            set("--wp-out", &c.mine),
            set("--wp-in", &c.theirs)
        )
    }
}

/// A monitor, by the system's name for it and where it was in the arrangement.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct MonitorId {
    pub name: String,
    pub x: i32,
    pub y: i32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub edge: Edge,
    /// The monitor the user chose. None: the one the pointer is on when WebPad starts. Not synced.
    pub monitor: Option<MonitorId>,
    /// The panel stays where the user put it (`float_at`) and fades in and out there. Neither is synced.
    pub detached: bool,
    /// Its top left corner in screen units; kept while attached, for the next time.
    pub float_at: Option<(i32, i32)>,
    pub panel_width: u32,
    pub panel_height: u32,
    pub vertical_tabs: bool,
    /// Vertical tab column folded to site icons.
    pub tabs_collapsed: bool,
    pub open_at_login: bool,
    /// Updates bring beta versions too. Not synced.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub betas: bool,
    /// Where the last download was saved; the save dialog starts there.
    pub download_dir: Option<std::path::PathBuf>,
    /// How much of what's behind the panel shows, in percent; text stays solid. Edgar picked 35.
    /// This one is the dark theme's; the light theme's is its own once either is changed (`None` = the same).
    pub see_through: u8,
    pub see_through_light: Option<u8>,
    /// Comms' tabs in a floating pill at the bottom (true) or in the bar at the top.
    pub comms_pill: bool,
    /// The same for every other pad.
    pub pads_pill: bool,
    /// Pads and the open pad's tabs in one dock along the bottom, no side strip (Edgar's pick 2026-12-27).
    pub dock: bool,
    /// Apps' own colors for tab, pad and dashboard icons; off = monochrome.
    pub color_icons: bool,
    pub theme: Theme,
    pub colors: Colors,
    /// A cloud-synced folder that carries pads, tabs and settings to the user's other computers.
    pub sync_dir: Option<std::path::PathBuf>,
    /// This computer, for the others' "pick up" list. Not synced. The id names its file in the sync folder.
    pub device_id: String,
    pub device_name: String,
}

impl Settings {
    pub fn see_through(&self, light: bool) -> u8 {
        if light { self.see_through_light.unwrap_or(self.see_through) } else { self.see_through }.min(MAX_SEE_THROUGH)
    }

    pub fn set_see_through(&mut self, light: bool, percent: u8) {
        let lights = self.see_through_light.get_or_insert(self.see_through);
        *(if light { lights } else { &mut self.see_through }) = percent;
    }

    /// The script that gives a Comms page WebPad's look.
    pub fn page_js(&self) -> String {
        let tint = |light| 1.0 - self.see_through(light) as f64 / 100.0;
        self.colors.page_js(tint(false), tint(true))
    }
}

impl Default for Settings {
    fn default() -> Self {
        Settings { edge: Edge::Right, monitor: None, detached: false, float_at: None, panel_width: 480, panel_height: 720, vertical_tabs: false, tabs_collapsed: false, open_at_login: true, betas: false, download_dir: None, see_through: 35, see_through_light: None, comms_pill: true, pads_pill: false, dock: true, color_icons: false, theme: Theme::System, colors: Colors::default(), sync_dir: None, device_id: String::new(), device_name: String::new() }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct Tab {
    pub id: TabId,
    pub url: String,
    pub title: String,
    /// Pinned tabs come first and can't be closed by accident.
    pub pinned: bool,
    /// Tab group name; a group's tabs are kept next to each other.
    pub group: Option<String>,
    /// Hibernated: its page is unloaded until it's picked again. Not saved: every tab starts unloaded.
    #[serde(skip)]
    pub asleep: bool,
    /// Sent a notification the user hasn't looked at yet. Not saved.
    #[serde(skip)]
    pub attention: bool,
    /// A second (third...) messenger account in Comms: its own cookie store, so it signs in separately.
    pub account: Option<uuid::Uuid>,
    /// The user's own name for the tab ("WhatsApp Business"), shown instead of the app's.
    pub label: Option<String>,
    /// In the PDF pad: the pad and tab the PDF was opened from, to go back to on closing. None = Home.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<(PadId, Option<TabId>)>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Pad {
    pub id: PadId,
    pub home_url: String,
    pub name: String,
    pub shields: bool,
    pub notifications: bool,
    pub tabs: Vec<Tab>,
    pub selected_tab: Option<TabId>,
    /// The permanent Comms pad: messengers' web apps as tabs. It can't be removed.
    pub comms: bool,
    /// Tabs shown beside the selected one in split view (at most 2 more).
    pub split: Vec<TabId>,
    /// Split panes stacked top to bottom instead of side by side.
    pub split_rows: bool,
    /// Each split pane's share of the room, from dragging the dividers; empty = equal.
    pub split_sizes: Vec<f64>,
    /// Comms already got its separate Messenger and Facebook tabs (done once, so closing one sticks).
    pub facebook_split: bool,
    /// Pinned pad: the tabs it had when pinned, with their addresses then. Those tabs can't be closed,
    /// and opening the pad brings them all back (woken, or re-made if gone). Empty = not pinned.
    pub pinned_tabs: Vec<(TabId, String)>,
    /// Made by WebPad for links opened from Comms; later links join it.
    pub links: bool,
}

impl Default for Pad {
    fn default() -> Self {
        Pad {
            id: uuid::Uuid::nil(),
            home_url: String::new(),
            name: String::new(),
            shields: true,
            notifications: true,
            tabs: Vec::new(),
            selected_tab: None,
            comms: false,
            split: Vec::new(),
            split_rows: false,
            split_sizes: Vec::new(),
            facebook_split: false,
            pinned_tabs: Vec::new(),
            links: false,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Session {
    pub version: u32,
    pub pads: Vec<Pad>,
    pub selected_pad: Option<PadId>,
    pub settings: Settings,
    /// Sites pinned on the Home dashboard, as URLs. Synced with the rest.
    pub favorites: Vec<String>,
    /// The Home dashboard of every pad's tabs is showing instead of a page. Not saved.
    #[serde(skip)]
    pub home: bool,
    /// With `home`: the Downloads page instead of the Home dashboard. Not saved.
    #[serde(skip)]
    pub home_downloads: bool,
    /// Recently closed tabs (pad, position, tab), newest last, for Ctrl+Z. Not saved.
    #[serde(skip)]
    pub closed: Vec<(PadId, usize, Tab)>,
}

impl Default for Session {
    fn default() -> Self {
        Session { version: 1, pads: Vec::new(), selected_pad: None, settings: Settings::default(), favorites: Vec::new(), home: false, home_downloads: false, closed: Vec::new() }
    }
}

impl Session {
    /// Add a site to the Home favorites (typed address, made a URL); false if not a site or already there.
    pub fn add_favorite(&mut self, input: &str) -> bool {
        match normalize_url(input) {
            Some(u) if !self.favorites.contains(&u) => {
                self.favorites.push(u);
                true
            }
            _ => false,
        }
    }
}

/// Trim, default to https, and accept only http(s) URLs with a host.
pub fn normalize_url(input: &str) -> Option<String> {
    let t = input.trim();
    if t.is_empty() {
        return None;
    }
    let with_scheme = if t.contains("://") { t.to_string() } else { format!("https://{t}") };
    let u = url::Url::parse(&with_scheme).ok()?;
    if !matches!(u.scheme(), "http" | "https") || u.host_str().is_none_or(str::is_empty) {
        return None;
    }
    Some(u.to_string())
}

/// Where new tabs start (Edgar, 2026-12-23: Google for new tabs and searches).
pub const NEW_TAB_URL: &str = "https://www.google.com/?hl=en";

/// What the address bar typed: a site address, else a Google search.
pub fn address_to_url(input: &str) -> Option<String> {
    let t = input.trim();
    if t.is_empty() {
        return None;
    }
    let looks_like_site = !t.contains(char::is_whitespace) && (t.contains("://") || t.contains('.') || t.starts_with("localhost"));
    if let Some(u) = normalize_url(t).filter(|_| looks_like_site) {
        return Some(u);
    }
    url::Url::parse_with_params("https://www.google.com/search", &[("q", t), ("hl", "en")]).ok().map(|u| u.to_string())
}

fn is_search(url: &str) -> bool {
    url.starts_with("https://www.google.com/search?")
}

/// After removing index `i` from a list now of length `len`: right neighbour, else left, else none.
fn neighbour(i: usize, len: usize) -> Option<usize> {
    if len == 0 { None } else { Some(i.min(len - 1)) }
}

pub(crate) fn new_tab_at(url: String) -> Tab {
    Tab { id: uuid::Uuid::new_v4(), url, ..Default::default() }
}

/// The messengers Comms starts with, as pinned tabs.
pub const COMMS_APPS: [&str; 5] = [
    "https://web.whatsapp.com/",
    // Meta closed messenger.com in April 2026; the chats live on Facebook now.
    "https://www.facebook.com/messages/",
    "https://www.facebook.com/",
    "https://web.telegram.org/a/",
    "https://www.instagram.com/direct/inbox/",
];

/// "(3) WhatsApp" and "Inbox (3)" style titles: the unread count messengers put in the page title.
pub fn unread(title: &str) -> u32 {
    let t = title.trim();
    let inner = t.strip_prefix('(').and_then(|r| r.split_once(')')).map(|(n, _)| n)
        .or_else(|| t.strip_suffix(')').and_then(|r| r.rsplit_once('(')).map(|(_, n)| n));
    inner.and_then(|n| n.trim().trim_end_matches('+').parse().ok()).unwrap_or(0)
}

/// The PDF pad: every PDF opens here. It exists only while a PDF is open. One fixed id, so its
/// stored data (pdf.js's page positions) and Ctrl+Z still fit when it comes back.
pub const PDF_PAD: PadId = uuid::Uuid::from_u128(0x5dfa_9ad0_0000_4000_8000_0000_0000_0001);

/// A web address that looks like a PDF: its path ends in .pdf. (Some are pages about one, like GitHub's.)
pub fn is_pdf_url(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.path().to_ascii_lowercase().ends_with(".pdf"))
}

/// Most tabs split view shows at once.
pub const MAX_PANES: usize = 3;

impl Pad {
    /// The tabs on screen: the selected one first, then its split partners that still exist.
    pub fn panes(&self) -> Vec<TabId> {
        let Some(sel) = self.selected_tab else { return Vec::new() };
        let mut out = vec![sel];
        for t in &self.split {
            if !out.contains(t) && out.len() < MAX_PANES && self.tabs.iter().any(|x| x.id == *t) {
                out.push(*t);
            }
        }
        out
    }
}

impl Session {
    /// Show `tab` beside the selected tab. False when split view is already full.
    pub fn split_add(&mut self, pad: PadId, tab: TabId) -> bool {
        let Some(p) = self.pad_mut(pad) else { return false };
        if p.panes().contains(&tab) || !p.tabs.iter().any(|t| t.id == tab) {
            return true;
        }
        if p.selected_tab.is_none() {
            p.selected_tab = Some(tab);
        } else if p.panes().len() >= MAX_PANES {
            return false;
        } else {
            p.split.retain(|t| p.tabs.iter().any(|x| x.id == *t));
            p.split.push(tab);
            p.split_sizes.clear();
        }
        if let Some(t) = p.tabs.iter_mut().find(|t| t.id == tab) {
            t.asleep = false;
        }
        true
    }

    /// Take `tab` out of split view (the selected tab hands its place to the next pane).
    pub fn split_remove(&mut self, pad: PadId, tab: TabId) {
        let Some(p) = self.pad_mut(pad) else { return };
        if p.selected_tab == Some(tab) {
            let next = p.panes().get(1).copied();
            if let Some(n) = next {
                p.selected_tab = Some(n);
            }
        }
        p.split.retain(|t| *t != tab);
        p.split_sizes.clear();
    }

    /// Back to one tab.
    pub fn split_clear(&mut self, pad: PadId) {
        if let Some(p) = self.pad_mut(pad) {
            p.split.clear();
            p.split_sizes.clear();
        }
    }

    /// Divider drag: one share per pane, each at least 10%; anything else is ignored.
    pub fn set_split_sizes(&mut self, pad: PadId, sizes: Vec<f64>) {
        let Some(p) = self.pad_mut(pad) else { return };
        let sum: f64 = sizes.iter().sum();
        if sizes.len() == p.panes().len() && sizes.len() > 1 && sizes.iter().all(|s| s.is_finite() && *s >= 0.1) && (sum - 1.0).abs() < 0.01 {
            p.split_sizes = sizes;
        }
    }

    pub fn set_split_rows(&mut self, pad: PadId, rows: bool) {
        if let Some(p) = self.pad_mut(pad) {
            p.split_rows = rows;
        }
    }

    /// Add the Comms pad, first, if this session doesn't have it yet.
    pub fn ensure_comms(&mut self) {
        if let Some(c) = self.pads.iter_mut().find(|p| p.comms) {
            // Teams left Comms (Edgar, 2026-12-24): older sessions lose their Teams tabs.
            let teams = |u: &str| url::Url::parse(u).ok().and_then(|u| u.host_str().map(|h| h.starts_with("teams.") || h.contains(".teams."))).unwrap_or(false);
            c.tabs.retain(|t| !teams(&t.url));
            if c.selected_tab.is_some_and(|s| !c.tabs.iter().any(|t| t.id == s)) {
                c.selected_tab = None;
            }
            // Older sessions: messenger.com now just sends people to Facebook's home page.
            for t in &mut c.tabs {
                if url::Url::parse(&t.url).ok().and_then(|u| u.host_str().map(|h| h == "messenger.com" || h.ends_with(".messenger.com"))).unwrap_or(false) {
                    t.url = COMMS_APPS[1].to_string();
                }
            }
            // Once: Messenger (Facebook's chats page) and the whole of Facebook as two tabs, adding
            // whichever is missing. The old Messenger tab may already sit on Facebook's home page.
            if !c.facebook_split {
                c.facebook_split = true;
                let fb = |u: &str| url::Url::parse(u).ok().filter(|u| u.host_str().is_some_and(|h| h == "facebook.com" || h.ends_with(".facebook.com")));
                let is_msgs = |u: &str| fb(u).is_some_and(|u| u.path().starts_with("/messages"));
                let is_site = |u: &str| fb(u).is_some_and(|u| !u.path().starts_with("/messages"));
                let after = c.tabs.iter().rposition(|t| fb(&t.url).is_some()).map_or(1.min(c.tabs.len()), |i| i + 1);
                let mut add = Vec::new();
                if !c.tabs.iter().any(|t| is_msgs(&t.url)) { add.push(COMMS_APPS[1]); }
                if !c.tabs.iter().any(|t| is_site(&t.url)) { add.push(COMMS_APPS[2]); }
                for (i, u) in add.into_iter().enumerate() {
                    c.tabs.insert(after + i, Tab { pinned: true, ..new_tab_at(u.to_string()) });
                }
            }
            return;
        }
        let tabs: Vec<Tab> = COMMS_APPS.iter().map(|u| Tab { pinned: true, ..new_tab_at(u.to_string()) }).collect();
        let pad = Pad {
            id: uuid::Uuid::new_v4(),
            home_url: COMMS_APPS[0].to_string(),
            name: "Comms".into(),
            selected_tab: None, // opens on its dashboard
            tabs,
            comms: true,
            facebook_split: true,
            ..Pad::default()
        };
        self.selected_pad.get_or_insert(pad.id);
        self.pads.insert(0, pad);
    }

    /// Another account of the same messenger in Comms: a pinned tab with its own storage, placed after
    /// that app's other tabs and selected so the user can sign in.
    pub fn add_account(&mut self, pad: PadId, url: &str) -> Option<TabId> {
        let p = self.pad_mut(pad).filter(|p| p.comms)?;
        let host = |u: &str| url::Url::parse(u).ok().and_then(|u| u.host_str().map(str::to_string));
        let h = host(url)?;
        let url = COMMS_APPS.iter().copied().find(|a| host(a).as_ref() == Some(&h)).unwrap_or(url); // the app's start page, not a chat
        let at = p.tabs.iter().rposition(|t| host(&t.url).as_ref() == Some(&h)).map_or(p.tabs.len(), |i| i + 1);
        let tab = Tab { pinned: true, account: Some(uuid::Uuid::new_v4()), ..new_tab_at(url.to_string()) };
        let id = tab.id;
        p.tabs.insert(at, tab);
        p.selected_tab = Some(id);
        self.home = false;
        Some(id)
    }

    /// Comms' dashboard: no tab selected.
    pub fn show_comms_home(&mut self, pad: PadId) {
        if let Some(p) = self.pad_mut(pad).filter(|p| p.comms) {
            p.selected_tab = None;
        }
    }

    fn pad_mut(&mut self, id: PadId) -> Option<&mut Pad> {
        self.pads.iter_mut().find(|p| p.id == id)
    }

    fn tab_mut(&mut self, id: TabId) -> Option<&mut Tab> {
        self.pads.iter_mut().flat_map(|p| p.tabs.iter_mut()).find(|t| t.id == id)
    }

    /// A new pad from what was typed: a site, or words, which become a Google search.
    /// Searches share one pad, and a new one takes the place of results nobody has clicked through yet.
    pub fn add_pad(&mut self, url: &str) -> Option<PadId> {
        let url = address_to_url(url)?;
        self.home = false;
        if is_search(&url) {
            if let Some(p) = self.pads.iter_mut().find(|p| is_search(&p.home_url) && p.pinned_tabs.is_empty()) {
                let tab = new_tab_at(url);
                p.tabs.retain(|t| !is_search(&t.url) || t.pinned || t.label.is_some() || t.group.is_some());
                p.selected_tab = Some(tab.id);
                p.tabs.push(tab);
                self.selected_pad = Some(p.id);
                return self.selected_pad;
            }
        }
        let host = url::Url::parse(&url).ok()?.host_str()?.to_string();
        let name = if is_search(&url) { "Search" } else { host.strip_prefix("www.").unwrap_or(&host) }.to_string();
        let tab = new_tab_at(url.clone());
        let pad = Pad {
            id: uuid::Uuid::new_v4(),
            home_url: url,
            name,
            selected_tab: Some(tab.id),
            tabs: vec![tab],
            ..Pad::default()
        };
        let id = pad.id;
        self.pads.push(pad);
        self.selected_pad = Some(id);
        Some(id)
    }

    /// A blank name goes back to the app's own; long ones are cut to 40 characters.
    pub fn rename_tab(&mut self, tab: TabId, name: &str) {
        let name: String = name.trim().chars().take(40).collect();
        if let Some(t) = self.tab_mut(tab) {
            t.label = (!name.is_empty()).then_some(name);
        }
    }

    /// Blank names are ignored; long ones are cut to 40 characters.
    pub fn rename_pad(&mut self, id: PadId, name: &str) {
        let name: String = name.trim().chars().take(40).collect();
        if let Some(p) = self.pad_mut(id).filter(|_| !name.is_empty()) {
            p.name = name;
        }
    }

    pub fn remove_pad(&mut self, id: PadId) {
        if id == PDF_PAD {
            // Closing every PDF: the one showing says where to go back to.
            let last = self.pad_mut(id).and_then(|p| p.selected_tab.or(p.tabs.first().map(|t| t.id)));
            if let Some(p) = self.pad_mut(id) {
                p.tabs.retain(|t| Some(t.id) == last);
                p.split.clear();
            }
            return last.into_iter().for_each(|t| self.close_tab(id, t));
        }
        let Some(i) = self.pads.iter().position(|p| p.id == id && !p.comms && p.pinned_tabs.is_empty()) else { return };
        self.pads.remove(i);
        if self.selected_pad == Some(id) {
            self.selected_pad = neighbour(i, self.pads.len()).map(|j| self.pads[j].id);
        }
    }

    pub fn move_pad(&mut self, id: PadId, to_index: usize) {
        // Comms stays first, so Alt+1 always opens it.
        let Some(i) = self.pads.iter().position(|p| p.id == id && !p.comms) else { return };
        let pad = self.pads.remove(i);
        let first = usize::from(self.pads.first().is_some_and(|p| p.comms));
        let to = to_index.clamp(first, self.pads.len());
        self.pads.insert(to, pad);
    }

    /// Drag-and-drop: the tab takes `onto`'s place and joins its pinned row or group, so
    /// pinned tabs stay first and groups stay together.
    pub fn move_tab(&mut self, pad: PadId, tab: TabId, onto: TabId) {
        let Some(p) = self.pad_mut(pad) else { return };
        let (Some(from), Some(to)) = (p.tabs.iter().position(|t| t.id == tab), p.tabs.iter().position(|t| t.id == onto)) else { return };
        let (pinned, group) = (p.tabs[to].pinned, p.tabs[to].group.clone());
        let mut t = p.tabs.remove(from);
        t.pinned = pinned;
        t.group = group;
        p.tabs.insert(to, t);
    }

    pub fn select_pad(&mut self, id: PadId) {
        let Some(p) = self.pad_mut(id) else { return };
        // A pinned pad comes back with all its saved tabs open.
        for (i, (tab, url)) in p.pinned_tabs.clone().into_iter().enumerate() {
            match p.tabs.iter_mut().find(|t| t.id == tab) {
                Some(t) => t.asleep = false,
                None => p.tabs.insert(i.min(p.tabs.len()), Tab { id: tab, url, ..Default::default() }),
            }
        }
        if p.selected_tab.is_none() && !p.comms {
            p.selected_tab = p.tabs.first().map(|t| t.id);
        }
        self.selected_pad = Some(id);
        self.home = false;
    }

    /// Pin: save the pad's tabs and addresses as they are now; the first one is the pad's address
    /// for new tabs. Unpin forgets them.
    pub fn pin_pad(&mut self, id: PadId, on: bool) {
        let Some(p) = self.pad_mut(id).filter(|p| !p.comms && p.id != PDF_PAD) else { return };
        p.pinned_tabs = if on { p.tabs.iter().map(|t| (t.id, t.url.clone())).collect() } else { Vec::new() };
        if let Some((_, url)) = p.pinned_tabs.first() {
            p.home_url = url.clone();
        }
    }

    /// A link a page opened in a new window. From Comms it leaves Comms: a new tab in the pad WebPad
    /// made for Comms links (the last one still open), else a new such pad. From a PDF: the pad the
    /// PDF came from. Elsewhere: same pad.
    pub fn open_link(&mut self, pad: PadId, url: &str) -> Option<TabId> {
        let target = self.web_pad(pad);
        self.new_tab(target, url)
    }

    /// The pad for a web page opened from `pad`, selected if it's another one: Comms and the PDF pad
    /// keep to their own.
    pub fn web_pad(&mut self, pad: PadId) -> PadId {
        let mut to = pad;
        if pad == PDF_PAD {
            // The PDF may itself have come from another PDF.
            let mut tab = self.pads.iter().find(|p| p.id == pad).and_then(|p| p.selected_tab);
            for _ in 0..self.pads.iter().find(|p| p.id == pad).map_or(0, |p| p.tabs.len()) {
                match tab.and_then(|t| self.tab_mut(t)).and_then(|t| t.from) {
                    Some((PDF_PAD, t)) => tab = t,
                    Some((p, _)) => {
                        to = p;
                        break;
                    }
                    None => break,
                }
            }
        }
        match self.pads.iter().find(|p| p.id == to && p.id != PDF_PAD && !p.comms) {
            Some(_) if to != pad => {
                self.selected_pad = Some(to);
                self.home = false;
                to
            }
            Some(_) => to,
            None => self.links_pad(),
        }
    }

    /// The pad WebPad made for things opened from Comms (the last one still open, else a new one), selected.
    pub fn links_pad(&mut self) -> PadId {
        let id = match self.pads.iter().rev().find(|p| p.links) {
            Some(p) => p.id,
            None => {
                let pad = Pad { id: uuid::Uuid::new_v4(), name: "Links".into(), links: true, home_url: NEW_TAB_URL.into(), ..Pad::default() };
                let id = pad.id;
                self.pads.push(pad);
                id
            }
        };
        self.selected_pad = Some(id);
        self.home = false;
        id
    }

    pub fn new_tab(&mut self, pad: PadId, url: &str) -> Option<TabId> {
        let url = normalize_url(url)?;
        let p = self.pad_mut(pad)?;
        let tab = new_tab_at(url);
        let id = tab.id;
        p.tabs.push(tab);
        p.selected_tab = Some(id);
        Some(id)
    }

    /// Show a local PDF (a downloaded or dropped file) in the PDF pad, made if it isn't there. `from` is
    /// the tab it was opened from; None = whatever is showing. Other files are refused.
    pub fn open_pdf(&mut self, path: &Path, from: Option<TabId>) -> Option<TabId> {
        let is_pdf = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf"));
        let url = url::Url::from_file_path(path).ok().filter(|_| is_pdf)?.to_string();
        let showing = self.pads.iter().find(|p| Some(p.id) == self.selected_pad && !self.home).map(|p| (p.id, p.selected_tab));
        let from = from.and_then(|t| Some((self.pad_of_tab(t)?, Some(t)))).or(showing);
        let tab = Tab { from, ..new_tab_at(url) };
        let id = tab.id;
        let p = self.pdf_pad();
        p.tabs.push(tab);
        p.selected_tab = Some(id);
        self.selected_pad = Some(PDF_PAD);
        self.home = false;
        Some(id)
    }

    /// PDFs opened before there was a PDF pad (0.1.25) move into it from the pads they were left in,
    /// where they showed that pad's site icon (Google's, for Links). A Links pad left empty goes.
    pub fn gather_pdfs(&mut self) {
        let local = |t: &Tab| t.url.starts_with("file:") && t.url.to_ascii_lowercase().ends_with(".pdf");
        let comms = self.pads.iter().find(|p| p.comms).map(|p| p.id);
        let (mut moved, mut show) = (Vec::new(), None);
        for p in self.pads.iter_mut().filter(|p| p.id != PDF_PAD) {
            let saved: Vec<TabId> = p.pinned_tabs.iter().map(|(t, _)| *t).collect(); // a pinned pad keeps its tabs
            let (pdfs, rest): (Vec<Tab>, Vec<Tab>) = std::mem::take(&mut p.tabs).into_iter().partition(|t| local(t) && !saved.contains(&t.id));
            p.tabs = rest;
            if let Some(sel) = p.selected_tab.filter(|s| pdfs.iter().any(|t| t.id == *s)) {
                p.selected_tab = p.tabs.last().map(|t| t.id);
                if self.selected_pad == Some(p.id) {
                    show = Some(sel);
                }
            }
            let back = if p.links && p.tabs.is_empty() { comms } else { Some(p.id) };
            moved.extend(pdfs.into_iter().map(|t| Tab { pinned: false, group: None, from: back.map(|b| (b, None)), ..t }));
        }
        if moved.is_empty() {
            return;
        }
        self.pads.retain(|p| !(p.links && p.tabs.is_empty()));
        let pdfs = self.pdf_pad();
        pdfs.selected_tab = show.or(pdfs.selected_tab).or(moved.last().map(|t| t.id));
        pdfs.tabs.extend(moved);
        if show.is_some() {
            self.selected_pad = Some(PDF_PAD);
        } else if self.selected_pad.is_some_and(|s| !self.pads.iter().any(|p| p.id == s)) {
            self.selected_pad = comms;
        }
    }

    fn pdf_pad(&mut self) -> &mut Pad {
        let i = self.pads.iter().position(|p| p.id == PDF_PAD).unwrap_or_else(|| {
            self.pads.push(Pad { id: PDF_PAD, name: "PDFs".into(), ..Pad::default() });
            self.pads.len() - 1
        });
        &mut self.pads[i]
    }

    /// A PDF was just closed: the PDF pad goes once it's empty and, if that PDF was `showing`, back to
    /// where it was opened from. If that's gone: the other open PDFs, else Home.
    fn after_pdf(&mut self, from: Option<(PadId, Option<TabId>)>, showing: bool) {
        let empty = self.pads.iter().any(|p| p.id == PDF_PAD && p.tabs.is_empty());
        if empty {
            self.pads.retain(|p| p.id != PDF_PAD);
        }
        if showing {
            match from.filter(|(pad, _)| self.pads.iter().any(|p| p.id == *pad)) {
                Some((pad, tab)) => {
                    self.select_pad(pad);
                    if let Some(t) = tab {
                        self.select_tab(pad, t);
                    }
                    return;
                }
                None if from.is_none() || empty => (self.home, self.home_downloads) = (true, false),
                None => {}
            }
        }
        if empty && self.selected_pad == Some(PDF_PAD) {
            self.selected_pad = self.pads.first().map(|p| p.id); // behind Home
        }
    }

    /// `tab` showed a PDF by itself, now open in the PDF pad, and has no page to go back to: close it,
    /// and its pad if that was all it had.
    pub fn drop_pdf_page(&mut self, tab: TabId) {
        let Some(pad) = self.pad_of_tab(tab).filter(|p| *p != PDF_PAD) else { return };
        let n = self.closed.len();
        self.close_tab(pad, tab);
        self.closed.truncate(n); // Ctrl+Z shouldn't bring back a duplicate
        if self.pads.iter().any(|p| p.id == pad && p.tabs.is_empty()) {
            self.remove_pad(pad);
        }
    }

    pub fn close_tab(&mut self, pad: PadId, tab: TabId) {
        let Some(p) = self.pad_mut(pad) else { return };
        if p.pinned_tabs.iter().any(|(t, _)| *t == tab) {
            return; // a pinned pad's saved tabs stay
        }
        let Some(i) = p.tabs.iter().position(|t| t.id == tab) else { return };
        // Side by side with another PDF: that one stays on screen.
        let alone = p.selected_tab == Some(tab) && p.panes().len() == 1;
        let t = p.tabs.remove(i);
        if p.selected_tab == Some(tab) {
            p.selected_tab = neighbour(i, p.tabs.len()).map(|j| p.tabs[j].id);
        }
        let from = t.from;
        // A removed Comms account loses its sign-in data, so it isn't offered back.
        if t.account.is_none() {
            self.closed.push((pad, i, t));
            if self.closed.len() > 20 {
                self.closed.remove(0);
            }
        }
        if pad == PDF_PAD {
            let showing = alone && !self.home && self.selected_pad == Some(pad);
            self.after_pdf(from, showing);
        }
    }

    /// Cmd/Ctrl+W. Comms' messenger tabs stay; the Links pad goes once its last tab closes, back to Comms.
    pub fn close_active_tab(&mut self) {
        let Some((pad, tab)) = self.active_tab() else { return };
        let Some(p) = self.pads.iter().find(|p| p.id == pad) else { return };
        if p.comms || p.tabs.iter().any(|t| t.id == tab && t.pinned) {
            return;
        }
        self.close_tab(pad, tab);
        if self.pads.iter().any(|p| p.id == pad && p.links && p.tabs.is_empty()) {
            self.remove_pad(pad);
            self.selected_pad = self.pads.iter().find(|p| p.comms).map(|p| p.id).or(self.selected_pad);
        }
    }

    /// Ctrl+Z: the last closed tab comes back where it was, selected.
    pub fn reopen_closed_tab(&mut self) -> Option<TabId> {
        while let Some((pad, i, t)) = self.closed.pop() {
            if pad == PDF_PAD {
                self.pdf_pad(); // it went with its last PDF
            }
            let Some(p) = self.pad_mut(pad) else { continue }; // its pad was removed since
            let id = t.id;
            p.tabs.insert(i.min(p.tabs.len()), t);
            p.selected_tab = Some(id);
            self.selected_pad = Some(pad);
            self.home = false;
            return Some(id);
        }
        None
    }

    pub fn select_tab(&mut self, pad: PadId, tab: TabId) {
        if let Some(p) = self.pad_mut(pad) {
            if let Some(t) = p.tabs.iter_mut().find(|t| t.id == tab) {
                t.asleep = false;
                t.attention = false;
                p.selected_tab = Some(tab);
                self.home = false;
            }
        }
    }

    /// A notification came from a tab the user isn't looking at.
    pub fn mark_attention(&mut self, tab: TabId) {
        if let Some(t) = self.pads.iter_mut().flat_map(|p| p.tabs.iter_mut()).find(|t| t.id == tab) {
            t.attention = true;
        }
    }

    /// Unload a tab's page to free memory. The pad's current tab moves to a neighbour first;
    /// a pad's only tab stays awake. Returns whether it went to sleep.
    pub fn hibernate_tab(&mut self, pad: PadId, tab: TabId) -> bool {
        let Some(p) = self.pad_mut(pad) else { return false };
        let Some(i) = p.tabs.iter().position(|t| t.id == tab) else { return false };
        if p.selected_tab == Some(tab) {
            let others: Vec<usize> = (0..p.tabs.len()).filter(|&j| j != i).collect();
            // Right neighbour, else left.
            let Some(&j) = others.iter().find(|&&j| j > i).or(others.last()) else { return false };
            p.tabs[j].asleep = false;
            p.selected_tab = Some(p.tabs[j].id);
        }
        p.tabs[i].asleep = true;
        true
    }

    /// Pinning moves the tab to the end of the pinned tabs and out of its group;
    /// unpinning moves it to just after them.
    pub fn set_tab_pinned(&mut self, pad: PadId, tab: TabId, on: bool) {
        let Some(p) = self.pad_mut(pad) else { return };
        let Some(i) = p.tabs.iter().position(|t| t.id == tab) else { return };
        let mut t = p.tabs.remove(i);
        t.pinned = on;
        if on {
            t.group = None;
        }
        let at = p.tabs.iter().take_while(|t| t.pinned).count();
        p.tabs.insert(at, t);
    }

    /// Joining a group moves the tab after the group's last tab (a new group goes to the end);
    /// leaving one moves it just past the group so the group stays together.
    pub fn set_tab_group(&mut self, pad: PadId, tab: TabId, group: Option<&str>) {
        let group = group.map(str::trim).filter(|g| !g.is_empty()).map(str::to_string);
        let Some(p) = self.pad_mut(pad) else { return };
        let Some(i) = p.tabs.iter().position(|t| t.id == tab) else { return };
        let mut t = p.tabs.remove(i);
        let anchor = group.as_ref().or(t.group.as_ref()).cloned();
        let last = anchor.and_then(|g| p.tabs.iter().rposition(|x| x.group.as_ref() == Some(&g)));
        let at = match (&group, last) {
            (_, Some(j)) => j + 1,
            (Some(_), None) => p.tabs.len(),
            (None, None) => i,
        };
        t.group = group;
        if t.group.is_some() {
            t.pinned = false;
        }
        p.tabs.insert(at, t);
    }

    /// A failed load (offline, blocked) reports an empty or blank URL; keep the tab's real one.
    pub fn set_tab_url(&mut self, tab: TabId, url: &str) {
        if url.is_empty() || url.starts_with("about:") {
            return;
        }
        if let Some(t) = self.tab_mut(tab) {
            t.url = url.to_string();
        }
    }

    /// The address a page moved to. Comms' Messenger tab keeps its chats: Facebook pages it wanders to
    /// aren't saved, and Facebook's feed sends it back to the last chat (returned, to load).
    pub fn page_url(&mut self, tab: TabId, url: &str) -> Option<String> {
        let fb = |u: &str| url::Url::parse(u).ok().filter(|u| u.host_str().is_some_and(|h| h == "facebook.com" || h.ends_with(".facebook.com")));
        let msgs = |u: &str| fb(u).is_some_and(|u| u.path().starts_with("/messages"));
        let in_comms = self.pads.iter().any(|p| p.comms && p.tabs.iter().any(|t| t.id == tab));
        let old = self.tab_mut(tab).map(|t| t.url.clone())?;
        if in_comms && msgs(&old) && fb(url).is_some() && !msgs(url) {
            let feed = fb(url).is_some_and(|u| matches!(u.path(), "/" | "/home.php"));
            return feed.then_some(old);
        }
        self.set_tab_url(tab, url);
        None
    }

    pub fn set_tab_title(&mut self, tab: TabId, title: &str) {
        if let Some(t) = self.tab_mut(tab) {
            t.title = title.to_string();
        }
    }

    pub fn set_shields(&mut self, pad: PadId, on: bool) {
        if let Some(p) = self.pad_mut(pad) {
            p.shields = on;
        }
    }

    pub fn set_notifications(&mut self, pad: PadId, on: bool) {
        if let Some(p) = self.pad_mut(pad) {
            p.notifications = on;
        }
    }

    pub fn pad_of_tab(&self, tab: TabId) -> Option<PadId> {
        self.pads.iter().find(|p| p.tabs.iter().any(|t| t.id == tab)).map(|p| p.id)
    }

    pub fn active_tab(&self) -> Option<(PadId, TabId)> {
        let pad = self.pads.iter().find(|p| Some(p.id) == self.selected_pad)?;
        Some((pad.id, pad.selected_tab?))
    }
}

fn with_suffix(path: &Path, suffix: &str) -> std::path::PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(suffix);
    s.into()
}

/// Missing file → empty session. Corrupt file → moved aside to `<path>.bad-<time>`, empty session.
/// Unreadable file (locked, permissions) → `Err`, file left untouched; the caller must not save over it.
pub fn load(path: &Path) -> std::io::Result<Session> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Session::default()),
        Err(e) => return Err(e),
    };
    match serde_json::from_str(&text) {
        Ok(s) => Ok(s),
        Err(_) => {
            let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
            let _ = std::fs::rename(path, with_suffix(path, &format!(".bad-{t}")));
            Ok(Session::default())
        }
    }
}

/// Atomic: write `<path>.tmp`, fsync, rename over `path`.
pub fn save(path: &Path, s: &Session) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = with_suffix(path, ".tmp");
    let mut f = std::fs::File::create(&tmp)?;
    f.write_all(serde_json::to_string_pretty(s)?.as_bytes())?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod home_tests {
    use super::*;

    #[test]
    fn picking_a_tab_leaves_home_and_clears_its_attention() {
        let mut s = Session::default();
        let pad = s.add_pad("claude.ai").unwrap();
        let tab = s.pads[0].tabs[0].id;
        s.home = true;
        s.mark_attention(tab);
        assert!(s.pads[0].tabs[0].attention);
        s.select_tab(pad, tab);
        assert!(!s.home && !s.pads[0].tabs[0].attention);
        s.home = true;
        s.select_pad(pad);
        assert!(!s.home);
    }
}

#[cfg(test)]
mod split_tests {
    use super::*;

    #[test]
    fn split_view_holds_at_most_three_tabs() {
        let mut s = Session::default();
        let pad = s.add_pad("a.com").unwrap();
        let a = s.pads[0].tabs[0].id;
        let b = s.new_tab(pad, "b.com").unwrap();
        let c = s.new_tab(pad, "c.com").unwrap();
        let d = s.new_tab(pad, "d.com").unwrap();
        s.select_tab(pad, a);
        assert!(s.split_add(pad, b));
        assert!(s.split_add(pad, c));
        assert!(!s.split_add(pad, d), "a fourth pane is refused");
        assert_eq!(s.pads[0].panes(), vec![a, b, c]);
        s.close_tab(pad, b);
        assert_eq!(s.pads[0].panes(), vec![a, c], "closed tabs leave the split");
        s.split_remove(pad, a);
        assert_eq!(s.pads[0].panes(), vec![c], "removing the main pane promotes the next");
        s.split_add(pad, d);
        s.split_clear(pad);
        assert_eq!(s.pads[0].panes(), vec![c]);
    }
}

#[cfg(test)]
mod comms_tests {
    use super::*;

    #[test]
    fn comms_is_added_once_first_and_cannot_be_removed() {
        let mut s = Session::default();
        let other = s.add_pad("example.com").unwrap();
        s.ensure_comms();
        s.ensure_comms();
        assert_eq!(s.pads.iter().filter(|p| p.comms).count(), 1);
        let c = &s.pads[0];
        assert!(c.comms && c.name == "Comms" && c.tabs.len() == COMMS_APPS.len() && c.tabs.iter().all(|t| t.pinned));
        assert_eq!(c.selected_tab, None, "opens on the dashboard");
        let (cid, t0) = (c.id, c.tabs[0].id);
        s.select_tab(cid, t0);
        s.show_comms_home(cid);
        assert_eq!(s.pads[0].selected_tab, None);
        s.show_comms_home(other);
        assert!(s.pads[1].selected_tab.is_some(), "only Comms has a dashboard");
        let id = cid;
        s.set_tab_url(t0, "");
        s.set_tab_url(t0, "about:blank");
        assert_eq!(s.pads[0].tabs[0].url, COMMS_APPS[0], "a failed load keeps the tab's address");
        let first = s.pads[1].tabs[0].id;
        s.new_tab(other, "https://example.org/");
        s.split_add(other, first);
        assert_eq!(s.pads[1].panes().len(), 2);
        s.set_split_sizes(other, vec![0.7, 0.3]);
        assert_eq!(s.pads[1].split_sizes, vec![0.7, 0.3]);
        s.set_split_sizes(other, vec![0.95, 0.05]);
        assert_eq!(s.pads[1].split_sizes, vec![0.7, 0.3], "a pane can't be dragged below 10%");
        s.split_clear(other);
        assert!(s.pads[1].split_sizes.is_empty());
        let a = s.add_account(cid, "https://web.whatsapp.com/").unwrap();
        let c = &s.pads[0];
        assert_eq!(c.tabs[1].id, a, "next to the first WhatsApp");
        assert!(c.tabs[1].pinned && c.tabs[1].account.is_some() && c.tabs[0].account.is_none());
        assert_eq!(c.selected_tab, Some(a));
        assert_eq!(s.add_account(other, "https://web.whatsapp.com/"), None, "only in Comms");
        s.remove_pad(id);
        assert!(s.pads.iter().any(|p| p.id == id));
        s.move_pad(other, 0);
        assert!(s.pads[0].comms, "nothing moves ahead of Comms");
        s.move_pad(id, 1);
        assert!(s.pads[0].comms, "Comms itself doesn't move");
        s.remove_pad(other);
        assert_eq!(s.pads.len(), 1);
    }

    #[test]
    fn reads_unread_counts_from_titles() {
        assert_eq!(unread("(3) WhatsApp"), 3);
        assert_eq!(unread("Messenger (12)"), 12);
        assert_eq!(unread("(99+) Telegram"), 99);
        assert_eq!(unread("WhatsApp"), 0);
        assert_eq!(unread("Notes (draft)"), 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn three_tabs() -> (Session, PadId, Vec<TabId>) {
        let mut s = Session::default();
        let p = s.add_pad("a.com").unwrap();
        let t0 = s.pads[0].tabs[0].id;
        let t1 = s.new_tab(p, "b.com").unwrap();
        let t2 = s.new_tab(p, "c.com").unwrap();
        (s, p, vec![t0, t1, t2])
    }

    fn tab_order(s: &Session, pad: PadId) -> Vec<String> {
        let p = s.pads.iter().find(|p| p.id == pad).unwrap();
        p.tabs.iter().map(|t| format!("{}{}{}", t.url.trim_start_matches("https://").trim_end_matches(".com/"), if t.pinned { "*" } else { "" }, t.group.as_deref().map(|g| format!("@{g}")).unwrap_or_default())).collect()
    }

    #[test]
    fn pads_rename_but_never_to_blank() {
        let (mut s, p, _) = three_tabs();
        s.rename_pad(p, "  Work stuff  ");
        s.rename_pad(p, "   ");
        assert_eq!(s.pads[0].name, "Work stuff");
        s.rename_pad(p, &"x".repeat(60));
        assert_eq!(s.pads[0].name.len(), 40);
        let t = s.pads[0].tabs[0].id;
        s.rename_tab(t, " Business ");
        assert_eq!(s.pads[0].tabs[0].label.as_deref(), Some("Business"));
        s.rename_tab(t, "");
        assert_eq!(s.pads[0].tabs[0].label, None);
    }

    #[test]
    fn closed_tabs_come_back_in_place_newest_first() {
        let (mut s, p, t) = three_tabs();
        s.close_tab(p, t[1]);
        s.close_tab(p, t[0]);
        s.home = true;
        assert_eq!(s.reopen_closed_tab(), Some(t[0]));
        assert_eq!(s.reopen_closed_tab(), Some(t[1]));
        assert_eq!(tab_order(&s, p), ["a", "b", "c"]);
        assert_eq!((s.pads[0].selected_tab, s.home), (Some(t[1]), false));
        assert_eq!(s.reopen_closed_tab(), None);
        let saved: Session = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert!(saved.closed.is_empty(), "not saved");
    }

    #[test]
    fn pdfs_open_in_their_own_pad_and_close_back_to_where_they_came_from() {
        let mut s = Session::default();
        s.ensure_comms();
        let (comms, chat) = (s.pads[0].id, s.pads[0].tabs[2].id);
        let web = s.add_pad("a.com").unwrap();
        let (a, b) = (s.pads[1].tabs[0].id, s.new_tab(web, "b.com").unwrap());
        let dir = std::env::temp_dir();
        assert_eq!(s.open_pdf(&dir.join("run.exe"), None), None);
        assert_eq!(s.open_pdf(Path::new("relative.pdf"), None), None);
        assert_eq!(s.pads.len(), 2, "no PDF, no pad");

        // From a tab that is no longer the one showing.
        let one = s.open_pdf(&dir.join("Report Q4.PDF"), Some(a)).unwrap();
        assert_eq!((s.selected_pad, s.active_tab()), (Some(PDF_PAD), Some((PDF_PAD, one))));
        assert!(s.pads[2].tabs[0].url.ends_with("Report%20Q4.PDF"));
        s.close_tab(PDF_PAD, one);
        assert_eq!((s.active_tab(), s.pads.len()), (Some((web, a)), 2), "pad gone, back at the tab");

        // Back to a chat while another PDF stays open.
        s.select_tab(web, b);
        let two = s.open_pdf(&dir.join("2.pdf"), None).unwrap();
        s.select_pad(comms);
        s.select_tab(comms, chat);
        let three = s.open_pdf(&dir.join("3.pdf"), Some(chat)).unwrap();
        s.close_active_tab();
        assert_eq!((s.active_tab(), s.pads.len()), (Some((comms, chat)), 3));
        assert_eq!(s.pads[2].selected_tab, Some(two));
        s.select_pad(web);
        s.close_tab(PDF_PAD, two); // closed from elsewhere: stay put
        assert_eq!((s.selected_pad, s.pads.len()), (Some(web), 2));

        // Ctrl+Z brings the pad back too, and it still knows its way.
        assert_eq!(s.reopen_closed_tab(), Some(two));
        assert_eq!(s.reopen_closed_tab(), Some(three));
        s.remove_pad(PDF_PAD);
        assert_eq!((s.active_tab(), s.pads.len()), (Some((comms, chat)), 2), "closing the whole pad");

        // From Home, and from a tab closed meanwhile.
        s.home = true;
        let four = s.open_pdf(&dir.join("4.pdf"), None).unwrap();
        assert!(!s.home);
        s.close_tab(PDF_PAD, four);
        assert!(s.home && s.selected_pad.is_some_and(|p| p != PDF_PAD));
        s.select_tab(web, b);
        s.select_pad(web);
        let five = s.open_pdf(&dir.join("5.pdf"), None).unwrap();
        s.close_tab(web, b);
        s.close_tab(PDF_PAD, five);
        assert_eq!(s.active_tab(), Some((web, a)));
    }

    #[test]
    fn web_pages_stay_out_of_the_pdf_pad() {
        let mut s = Session::default();
        s.ensure_comms();
        let web = s.add_pad("a.com").unwrap();
        let dir = std::env::temp_dir();
        s.open_pdf(&dir.join("1.pdf"), None);
        s.open_pdf(&dir.join("2.pdf"), None); // from the first PDF
        let t = s.open_link(PDF_PAD, "https://b.com/").unwrap();
        assert_eq!(s.active_tab(), Some((web, t)), "a link in a PDF opens where the PDF came from");
        s.select_pad(s.pads[0].id);
        s.open_pdf(&dir.join("3.pdf"), None);
        let t = s.open_link(PDF_PAD, "https://c.com/").unwrap();
        assert!(s.pads.iter().any(|p| p.links && p.tabs[0].id == t), "never into Comms");

        // A pad opened straight on a PDF goes once the PDF has moved to its own pad.
        s.pads.retain(|p| p.id != PDF_PAD);
        s.add_pad("x.com/a.pdf");
        let page = s.active_tab().unwrap().1;
        let pdf = s.open_pdf(&dir.join("a.pdf"), Some(page)).unwrap();
        s.drop_pdf_page(page);
        assert!(s.pad_of_tab(page).is_none() && s.active_tab() == Some((PDF_PAD, pdf)));
        s.close_tab(PDF_PAD, pdf);
        assert!(s.home);
    }

    #[test]
    fn older_pdf_tabs_move_into_the_pdf_pad() {
        let mut s = Session::default();
        s.ensure_comms();
        let comms = s.pads[0].id;
        let web = s.add_pad("a.com").unwrap();
        let site = s.pads[1].tabs[0].id;
        let pdf = |n: &str| new_tab_at(format!("file:///tmp/{n}.pdf"));
        let (one, two) = (pdf("1"), pdf("2"));
        let (a, b) = (one.id, two.id);
        s.pad_mut(web).unwrap().tabs.push(one);
        let links = s.links_pad();
        s.pad_mut(links).unwrap().tabs.push(two);
        s.pad_mut(links).unwrap().selected_tab = Some(b);
        s.gather_pdfs();
        assert!(!s.pads.iter().any(|p| p.links), "the emptied Links pad goes");
        assert_eq!(s.active_tab(), Some((PDF_PAD, b)), "still looking at the same PDF");
        assert_eq!(s.pads[1].tabs.iter().map(|t| t.id).collect::<Vec<_>>(), [site]);
        let once = s.clone();
        s.gather_pdfs();
        assert_eq!(s, once);
        s.close_tab(PDF_PAD, b);
        assert_eq!(s.selected_pad, Some(comms));
        s.close_tab(PDF_PAD, a);
        assert!(s.pads.iter().all(|p| p.id != PDF_PAD));
    }

    #[test]
    fn pdf_urls() {
        assert!(is_pdf_url("https://x.com/a/B.PDF?dl=1#page=2"));
        assert!(!is_pdf_url("https://x.com/view?file=a.pdf") && !is_pdf_url("file:///a.pdf"));
    }

    #[test]
    fn hibernate_moves_off_the_tab_and_wakes_on_select() {
        let mut s = Session::default();
        let pad = s.add_pad("a.com").unwrap();
        let a = s.pads[0].tabs[0].id;
        assert!(!s.hibernate_tab(pad, a), "a pad's only tab stays awake");
        let b = s.new_tab(pad, "b.com").unwrap();
        assert!(s.hibernate_tab(pad, b));
        assert_eq!(s.pads[0].selected_tab, Some(a), "moved to the neighbour");
        assert!(s.pads[0].tabs[1].asleep);
        s.select_tab(pad, b);
        assert!(!s.pads[0].tabs[1].asleep);
        assert!(s.hibernate_tab(pad, a) && s.pads[0].tabs[0].asleep && s.pads[0].selected_tab == Some(b));
        let json = serde_json::to_string(&s).unwrap();
        assert!(!json.contains("asleep"), "not saved");
    }

    #[test]
    fn drag_tabs_to_reorder() {
        let mut s = Session::default();
        let pad = s.add_pad("a.com").unwrap();
        let b = s.new_tab(pad, "b.com").unwrap();
        let c = s.new_tab(pad, "c.com").unwrap();
        let a = s.pads[0].tabs[0].id;
        s.move_tab(pad, c, a);
        assert_eq!(tab_order(&s, pad), ["c", "a", "b"]);
        s.move_tab(pad, c, b);
        assert_eq!(tab_order(&s, pad), ["a", "b", "c"]);
        s.set_tab_pinned(pad, a, true);
        s.set_tab_group(pad, b, Some("g"));
        s.move_tab(pad, c, b); // dropped into the group: joins it
        assert_eq!(tab_order(&s, pad), ["a*", "b@g", "c@g"]);
        s.move_tab(pad, b, a); // dropped on a pinned tab: pinned
        assert_eq!(tab_order(&s, pad), ["b*", "a*", "c@g"]);
    }

    #[test]
    fn pin_and_group_tabs() {
        let mut s = Session::default();
        let pad = s.add_pad("a.com").unwrap();
        let ids: Vec<TabId> = ["b.com", "c.com", "d.com"].iter().map(|u| s.new_tab(pad, u).unwrap()).collect();
        let a = s.pads[0].tabs[0].id;
        s.set_tab_pinned(pad, ids[1], true);
        assert_eq!(tab_order(&s, pad), ["c*", "a", "b", "d"]);
        s.set_tab_group(pad, a, Some(" work "));
        assert_eq!(tab_order(&s, pad), ["c*", "b", "d", "a@work"]);
        s.set_tab_group(pad, ids[0], Some("work"));
        assert_eq!(tab_order(&s, pad), ["c*", "d", "a@work", "b@work"]);
        s.set_tab_group(pad, ids[1], Some("work")); // grouping unpins
        assert_eq!(tab_order(&s, pad), ["d", "a@work", "b@work", "c@work"]);
        s.set_tab_group(pad, a, None); // leaves the group, which stays together
        assert_eq!(tab_order(&s, pad), ["d", "b@work", "c@work", "a"]);
        s.set_tab_pinned(pad, ids[0], true); // pinning leaves the group
        assert_eq!(tab_order(&s, pad), ["b*", "d", "c@work", "a"]);
        s.set_tab_pinned(pad, ids[0], false);
        assert_eq!(tab_order(&s, pad), ["b", "d", "c@work", "a"]);
        s.set_tab_group(pad, ids[2], Some("  ")); // blank name = no group
        assert_eq!(tab_order(&s, pad), ["b", "d", "c@work", "a"]);
    }

    #[test]
    fn pinned_pad_keeps_and_brings_back_its_tabs() {
        let mut s = Session::default();
        let p = s.add_pad("example.com").unwrap();
        let first = s.pads[0].tabs[0].id;
        let second = s.new_tab(p, "example.org").unwrap();
        s.pin_pad(p, true);
        assert_eq!(s.pads[0].home_url, "https://example.com/", "first saved tab is the pad's address");
        let extra = s.new_tab(p, "news.example.net").unwrap();
        s.close_tab(p, first);
        s.close_tab(p, extra);
        assert_eq!(s.pads[0].tabs.len(), 2, "saved tabs can't be closed, others can");
        s.pads[0].tabs.retain(|t| t.id != second); // gone some other way (e.g. an old sync copy)
        s.pads[0].tabs[0].asleep = true;
        s.remove_pad(p);
        assert_eq!(s.pads.len(), 1, "a pinned pad can't be removed");
        s.select_pad(p);
        let t = &s.pads[0].tabs;
        assert_eq!((t.len(), t[1].id, t[1].url.as_str(), t[0].asleep), (2, second, "https://example.org/", false));
        s.pin_pad(p, false);
        s.close_tab(p, first);
        assert_eq!(s.pads[0].tabs.len(), 1);
    }

    #[test]
    fn new_pad_from_words_is_a_google_search() {
        let mut s = Session::default();
        s.add_pad("cheap flights dubai").unwrap();
        assert_eq!(s.pads[0].tabs[0].url, "https://www.google.com/search?q=cheap+flights+dubai&hl=en");
        assert_eq!(s.pads[0].name, "Search");
    }

    #[test]
    fn searches_share_one_pad_and_leave_home() {
        let mut s = Session { home: true, ..Default::default() };
        let p = s.add_pad("cheap flights").unwrap();
        assert!(!s.home);
        s.add_pad("example.com").unwrap();
        assert_eq!(s.add_pad("hotels"), Some(p));
        assert_eq!((s.pads.len(), s.pads[0].tabs.len(), s.selected_pad), (2, 1, Some(p)));
        assert_eq!(s.pads[0].selected_tab, Some(s.pads[0].tabs[0].id));
        s.pads[0].tabs[0].url = "https://hotel.com/".into(); // a result was opened: it stays
        s.add_pad("weather");
        assert_eq!(s.pads[0].tabs.len(), 2);
        s.pin_pad(p, true); // a pinned pad's tabs are its own
        assert_ne!(s.add_pad("news"), Some(p));
    }

    #[test]
    fn comms_links_open_outside_comms() {
        let mut s = Session::default();
        s.ensure_comms();
        let comms = s.pads.iter().find(|p| p.comms).unwrap().id;
        let mine = s.add_pad("github.com").unwrap();
        s.open_link(comms, "https://github.com/rust-lang").unwrap();
        s.open_link(comms, "https://youtube.com/watch?v=1").unwrap();
        let links: Vec<_> = s.pads.iter().filter(|p| p.links).collect();
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].tabs.len(), 2);
        assert_eq!(s.selected_pad, Some(links[0].id));
        assert_eq!(s.pads.iter().find(|p| p.id == mine).unwrap().tabs.len(), 1);
        assert_eq!(s.pads.iter().find(|p| p.comms).unwrap().tabs.len(), COMMS_APPS.len());
        // Links pad closed: the next link makes a new one.
        let l = links[0].id;
        s.remove_pad(l);
        s.open_link(comms, "https://example.com").unwrap();
        assert_eq!(s.pads.iter().filter(|p| p.links).map(|p| p.tabs.len()).collect::<Vec<_>>(), vec![1]);
        // Not from Comms: same pad.
        s.open_link(mine, "https://example.com").unwrap();
        assert_eq!(s.pads.iter().find(|p| p.id == mine).unwrap().tabs.len(), 2);
    }

    #[test]
    fn messenger_tab_keeps_its_chat() {
        let mut s = Session::default();
        s.ensure_comms();
        let c = s.pads.iter().find(|p| p.comms).unwrap();
        let m = c.tabs.iter().find(|t| t.url == COMMS_APPS[1]).unwrap().id;
        let f = c.tabs.iter().find(|t| t.url == COMMS_APPS[2]).unwrap().id;
        assert_eq!(s.page_url(m, "https://www.facebook.com/messages/t/123"), None);
        assert_eq!(s.page_url(m, "https://www.facebook.com/"), Some("https://www.facebook.com/messages/t/123".into()));
        assert_eq!(s.page_url(m, "https://www.facebook.com/someone"), None);
        assert_eq!(s.tab_mut(m).unwrap().url, "https://www.facebook.com/messages/t/123");
        assert_eq!(s.page_url(f, "https://www.facebook.com/someone"), None);
        assert_eq!(s.tab_mut(f).unwrap().url, "https://www.facebook.com/someone");
    }

    #[test]
    fn close_active_tab_spares_comms_and_ends_links() {
        let mut s = Session::default();
        s.ensure_comms();
        let comms = s.pads.iter().find(|p| p.comms).unwrap().id;
        s.select_pad(comms);
        let n = s.pads[0].tabs.len();
        s.close_active_tab();
        assert_eq!(s.pads.iter().find(|p| p.comms).unwrap().tabs.len(), n);
        s.open_link(comms, "https://a.com/").unwrap();
        s.open_link(comms, "https://b.com/").unwrap();
        s.close_active_tab();
        assert!(s.pads.iter().any(|p| p.links));
        s.close_active_tab();
        assert!(!s.pads.iter().any(|p| p.links));
        assert_eq!(s.selected_pad, Some(comms));
    }

    #[test]
    fn teams_leaves_comms() {
        let mut s = Session::default();
        s.ensure_comms();
        let c = &mut s.pads[0];
        let t = new_tab_at("https://teams.microsoft.com/v2/".into());
        c.selected_tab = Some(t.id);
        c.tabs.push(t);
        s.ensure_comms();
        assert!(!s.pads[0].tabs.iter().any(|t| t.url.contains("teams")));
        assert_eq!(s.pads[0].selected_tab, None);
    }

    #[test]
    fn favorites_are_sites_once() {
        let mut s = Session::default();
        assert!(s.add_favorite("github.com"));
        assert!(!s.add_favorite("https://github.com/"), "no duplicates");
        assert!(!s.add_favorite("not a site"));
        assert_eq!(s.favorites, ["https://github.com/"]);
    }

    #[test]
    fn address_bar_sites_and_searches() {
        assert_eq!(address_to_url("github.com/pulls").as_deref(), Some("https://github.com/pulls"));
        assert_eq!(address_to_url("localhost:3000").as_deref(), Some("https://localhost:3000/"));
        assert_eq!(address_to_url("rust tao crate").as_deref(), Some("https://www.google.com/search?q=rust+tao+crate&hl=en"));
        assert_eq!(address_to_url("weather").as_deref(), Some("https://www.google.com/search?q=weather&hl=en"));
        assert_eq!(address_to_url("javascript:alert(1)").as_deref(), Some("https://www.google.com/search?q=javascript%3Aalert%281%29&hl=en"));
        assert_eq!(address_to_url("  "), None);
    }

    #[test]
    fn normalize_url_cases() {
        assert_eq!(normalize_url("gmail.com").as_deref(), Some("https://gmail.com/"));
        assert_eq!(normalize_url("  https://x.com ").as_deref(), Some("https://x.com/"));
        assert_eq!(normalize_url("http://example.org/a").as_deref(), Some("http://example.org/a"));
        assert_eq!(normalize_url("javascript:alert(1)"), None);
        assert_eq!(normalize_url("file:///etc/passwd"), None);
        assert_eq!(normalize_url(""), None);
    }

    #[test]
    fn add_pad_selects_it_with_one_tab() {
        let mut s = Session::default();
        let p = s.add_pad("www.notion.so").unwrap();
        assert_eq!(s.selected_pad, Some(p));
        let pad = &s.pads[0];
        assert_eq!(pad.name, "notion.so");
        assert!(pad.shields);
        assert!(pad.notifications);
        assert_eq!(pad.tabs.len(), 1);
        assert_eq!(pad.selected_tab, Some(pad.tabs[0].id));
    }

    #[test]
    fn close_last_tab_selects_none() {
        let mut s = Session::default();
        let p = s.add_pad("x.com").unwrap();
        let t = s.pads[0].tabs[0].id;
        s.close_tab(p, t);
        assert!(s.pads[0].tabs.is_empty());
        assert_eq!(s.pads[0].selected_tab, None);
    }

    #[test]
    fn close_selected_tab_selects_right_then_left_neighbour() {
        let (mut s, p, t) = three_tabs();
        s.select_tab(p, t[1]);
        s.close_tab(p, t[1]);
        assert_eq!(s.pads[0].selected_tab, Some(t[2]));
        s.close_tab(p, t[2]);
        assert_eq!(s.pads[0].selected_tab, Some(t[0]));
    }

    #[test]
    fn closing_unselected_tab_keeps_selection() {
        let (mut s, p, t) = three_tabs();
        s.select_tab(p, t[0]);
        s.close_tab(p, t[2]);
        assert_eq!(s.pads[0].selected_tab, Some(t[0]));
    }

    #[test]
    fn remove_selected_pad_selects_neighbour() {
        let mut s = Session::default();
        let a = s.add_pad("a.com").unwrap();
        let b = s.add_pad("b.com").unwrap();
        let c = s.add_pad("c.com").unwrap();
        s.select_pad(b);
        s.remove_pad(b);
        assert_eq!(s.selected_pad, Some(c));
        s.remove_pad(c);
        assert_eq!(s.selected_pad, Some(a));
        s.remove_pad(a);
        assert_eq!(s.selected_pad, None);
        assert!(s.pads.is_empty());
    }

    #[test]
    fn move_pad_clamps_index() {
        let mut s = Session::default();
        let a = s.add_pad("a.com").unwrap();
        s.add_pad("b.com");
        s.add_pad("c.com");
        s.move_pad(a, 99);
        assert_eq!(s.pads[2].id, a);
        s.move_pad(a, 0);
        assert_eq!(s.pads[0].id, a);
    }

    #[test]
    fn tab_helpers() {
        let (mut s, p, t) = three_tabs();
        s.set_tab_url(t[0], "https://z.com/");
        s.set_tab_title(t[0], "Z");
        assert_eq!(s.pads[0].tabs[0].url, "https://z.com/");
        assert_eq!(s.pads[0].tabs[0].title, "Z");
        assert_eq!(s.pad_of_tab(t[1]), Some(p));
        assert_eq!(s.active_tab(), Some((p, t[2])));
        s.set_shields(p, false);
        s.set_notifications(p, false);
        assert!(!s.pads[0].shields && !s.pads[0].notifications);
    }

    #[test]
    fn unknown_ids_are_ignored() {
        let (mut s, p, _) = three_tabs();
        let before = s.clone();
        let ghost = uuid::Uuid::new_v4();
        s.remove_pad(ghost);
        s.select_pad(ghost);
        s.close_tab(p, ghost);
        s.select_tab(p, ghost);
        assert_eq!(s.new_tab(ghost, "x.com"), None);
        assert_eq!(s, before);
    }

    #[test]
    fn save_then_load_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("session.json");
        let (mut s, _, _) = three_tabs();
        s.settings.edge = Edge::Left;
        save(&path, &s).unwrap();
        assert_eq!(load(&path).unwrap(), s);
    }

    #[test]
    fn load_missing_file_is_empty() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(load(&dir.path().join("nope.json")).unwrap(), Session::default());
    }

    #[test]
    fn load_fills_missing_fields_and_ignores_unknown() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("session.json");
        std::fs::write(&path, r#"{"future":1,"pads":[{"id":"6f3c1d2e-0000-4000-8000-000000000000","home_url":"https://x.com/"}]}"#).unwrap();
        let s = load(&path).unwrap();
        assert_eq!(s.version, 1);
        assert_eq!(s.settings.panel_width, 480);
        assert_eq!(s.settings.edge, Edge::Right);
        assert!(s.pads[0].shields && s.pads[0].notifications);
    }

    fn bad_files(dir: &std::path::Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(dir).unwrap().filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with("session.json.bad")).collect();
        v.sort();
        v
    }

    #[test]
    fn load_corrupt_file_keeps_backup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("session.json");
        std::fs::write(&path, "{not json").unwrap();
        assert_eq!(load(&path).unwrap(), Session::default());
        let bad = bad_files(dir.path());
        assert_eq!(bad.len(), 1);
        assert_eq!(std::fs::read_to_string(dir.path().join(&bad[0])).unwrap(), "{not json");
    }

    #[test]
    fn second_corruption_keeps_first_backup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("session.json");
        std::fs::write(&path, "{one").unwrap();
        load(&path).unwrap();
        std::fs::write(&path, "{two").unwrap();
        load(&path).unwrap();
        assert_eq!(bad_files(dir.path()).len(), 2);
    }

    #[test]
    fn unreadable_file_is_an_error_and_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("session.json");
        std::fs::create_dir(&path).unwrap(); // reading a directory fails like a locked file
        assert!(load(&path).is_err());
        assert!(path.exists());
        assert!(bad_files(dir.path()).is_empty());
    }

    #[test]
    fn unknown_enum_values_from_newer_builds_fall_back() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("session.json");
        std::fs::write(&path, r#"{"settings":{"edge":"middle","theme":"holo"},"pads":[]}"#).unwrap();
        let s = load(&path).unwrap();
        assert_eq!(s.settings.edge, Edge::Right);
        assert_eq!(s.settings.theme, Theme::System);
    }

    #[test]
    fn see_through_replaces_the_old_glass_settings() {
        let old: Settings = serde_json::from_str(r#"{"opacity":60,"glass":3,"material":"mica"}"#).unwrap();
        assert_eq!(old.see_through(false), 35);
        let s = Settings { see_through: 100, ..Default::default() };
        assert_eq!(s.see_through(false), MAX_SEE_THROUGH);
        assert!(s.page_js().contains(&format!("'--wp-tint','{:.2}'", 1.0 - MAX_SEE_THROUGH as f64 / 100.0)));
    }

    #[test]
    fn dark_and_light_keep_their_own_see_through() {
        let mut s: Settings = serde_json::from_str(r#"{"see_through":60}"#).unwrap(); // from before they were separate
        assert_eq!((s.see_through(false), s.see_through(true)), (60, 60));
        s.set_see_through(false, 20);
        assert_eq!((s.see_through(false), s.see_through(true)), (20, 60));
        s.set_see_through(true, 5);
        assert_eq!((s.see_through(false), s.see_through(true)), (20, 5));
        let js = s.page_js();
        assert!(js.contains("'--wp-tint','0.80'") && js.contains("'--wp-tint-light','0.95'"));
    }

    #[test]
    fn save_is_atomic() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("session.json");
        save(&path, &Session::default()).unwrap();
        assert!(!dir.path().join("session.json.tmp").exists());
        let _: Session = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    }

    #[test]
    fn old_messenger_tabs_move_to_facebook_messages() {
        let mut s = Session::default();
        s.ensure_comms();
        s.pads[0].tabs[1].url = "https://www.messenger.com/t/123".into();
        s.ensure_comms();
        assert_eq!(s.pads[0].tabs[1].url, "https://www.facebook.com/messages/");
        assert_eq!(s.pads[0].tabs[0].url, COMMS_APPS[0]);
        assert_eq!(s.pads[0].tabs.len(), COMMS_APPS.len(), "a new Comms already has both");
    }

    #[test]
    fn old_comms_gets_messenger_and_facebook_once() {
        let mut s = Session::default();
        s.ensure_comms();
        let c = &mut s.pads[0];
        c.facebook_split = false;
        c.tabs.remove(2); // no Facebook tab
        c.tabs[1].url = "https://www.facebook.com/".into(); // the old Messenger tab, redirected
        s.ensure_comms();
        let urls: Vec<&str> = s.pads[0].tabs.iter().map(|t| t.url.as_str()).collect();
        assert_eq!(&urls[1..3], &["https://www.facebook.com/", "https://www.facebook.com/messages/"]);
        assert_eq!(urls.len(), COMMS_APPS.len());
        s.pads[0].tabs.remove(2); // closing one by hand sticks
        s.ensure_comms();
        assert_eq!(s.pads[0].tabs.len(), COMMS_APPS.len() - 1);
    }
}
