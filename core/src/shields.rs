//! Brave-style shields: ad/tracker blocking via Brave's adblock engine, and HTTPS upgrade.
use adblock::lists::{FilterSet, ParseOptions};
use adblock::request::Request;
use adblock::Engine;

/// Date the vendored lists were fetched; rewritten by scripts/update-lists.sh.
/// macOS uses it as the cache key for compiled WebKit rule lists.
pub const LISTS_VERSION: &str = "2026-12-21";

pub const EASYLIST: &str = include_str!("../lists/easylist.txt");
pub const EASYPRIVACY: &str = include_str!("../lists/easyprivacy.txt");

/// Holds an `adblock::Engine`; not `Send`, so keep it on the main thread.
pub struct Shields {
    engine: Engine,
}

impl Shields {
    fn from_lists(lists: &[&str]) -> Shields {
        let mut set = FilterSet::new(false);
        for l in lists {
            set.add_filter_list(l.to_string(), ParseOptions::default());
        }
        Shields { engine: Engine::new_with_filter_set(set) }
    }

    pub fn bundled() -> Shields {
        Self::from_lists(&[EASYLIST, EASYPRIVACY])
    }

    pub fn from_list(text: &str) -> Shields {
        Self::from_lists(&[text])
    }

    /// `request_type` uses adblock's names: script, image, stylesheet, xmlhttprequest, document, …
    pub fn should_block(&self, url: &str, source_url: &str, request_type: &str) -> bool {
        if request_type == "document" {
            return false;
        }
        match Request::new(url, source_url, request_type, "GET") {
            Ok(r) => self.engine.check_network_request(&r).should_block(),
            Err(_) => false,
        }
    }
}

/// `http://` → `https://`, except localhost, `*.local`, single-label hosts, IP literals and custom ports.
pub fn https_upgrade(url: &str) -> Option<String> {
    let mut u = url::Url::parse(url).ok()?;
    if u.scheme() != "http" {
        return None;
    }
    match u.host()? {
        url::Host::Ipv4(_) | url::Host::Ipv6(_) => return None,
        url::Host::Domain(d) => {
            let d = d.to_ascii_lowercase();
            if !d.contains('.') || d.ends_with(".localhost") || d.ends_with(".local") {
                return None;
            }
        }
    }
    if u.port().is_some() {
        return None;
    }
    u.set_scheme("https").ok()?;
    Some(u.to_string())
}

/// The same upgrade as `https_upgrade`, as WebKit content rules (macOS applies it to every load).
pub fn https_upgrade_rules_json() -> String {
    let ignore = [
        r"^http://[^./:]+[:/]",
        r"^http://[^/]*:[0-9]+/",
        r"^http://[^/:]*\.localhost[:/]",
        r"^http://[^/:]*\.local[:/]",
        r"^http://[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+[:/]",
        r"^http://\[",
    ];
    let mut rules = vec![serde_json::json!({"trigger": {"url-filter": "^http://"}, "action": {"type": "make-https"}})];
    rules.extend(ignore.iter().map(|f| serde_json::json!({"trigger": {"url-filter": f}, "action": {"type": "ignore-previous-rules"}})));
    serde_json::Value::Array(rules).to_string()
}

/// One tab's HTTPS upgrades, with a way out of loops: if the page we upgraded comes back
/// as http (the https site redirects to http), the second time it loads as http.
#[derive(Default)]
pub struct UpgradeGuard {
    last: Option<String>,
}

impl UpgradeGuard {
    /// `Some(https_url)` to load instead of `url`, or `None` to let `url` load.
    pub fn decide(&mut self, url: &str) -> Option<String> {
        if self.last.as_deref() == Some(url) {
            self.last = None;
            return None;
        }
        let up = https_upgrade(url)?;
        self.last = Some(url.to_string());
        Some(up)
    }
}

const CHUNK: usize = 50_000;

/// The name WebKit keeps compiled rule list `n` of `total` under.
pub fn rule_list_id(prefix: &str, n: usize, total: usize) -> String {
    format!("{prefix}{n:02}-of-{total:02}")
}

/// The compiled lists among `have`, if every one is there; empty = build them all (again).
pub fn all_rule_lists(prefix: &str, have: &[String]) -> Vec<String> {
    let total = have.iter().find_map(|id| id.strip_prefix(prefix)?.split_once("-of-")?.1.parse().ok()).unwrap_or(0);
    let want: Vec<String> = (0..total).map(|n| rule_list_id(prefix, n, total)).collect();
    if want.iter().all(|id| have.contains(id)) { want } else { Vec::new() }
}

/// WebKit content-blocker JSON for the lists, split into arrays of at most 50 000 rules.
pub fn content_blocking_json(list_texts: &[&str]) -> Vec<String> {
    let mut set = FilterSet::new(true); // into_content_blocking needs debug mode
    for l in list_texts {
        set.add_filter_list(l.to_string(), ParseOptions::default());
    }
    let Ok((rules, _unsupported)) = set.into_content_blocking() else { return Vec::new() };
    rules
        .chunks(CHUNK)
        .filter_map(|c| serde_json::to_string(c).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    const LIST: &str = "||ads.example.com^\n@@||ads.example.com/allowed.js\n";

    #[test]
    fn half_built_rule_lists_are_built_again() {
        let ids: Vec<String> = (0..3).map(|n| rule_list_id("v2-", n, 3)).collect();
        assert_eq!(all_rule_lists("v2-", &ids), ids);
        assert!(all_rule_lists("v2-", &ids[..2]).is_empty());
        assert!(all_rule_lists("v2-", &["v2-00".into(), "v1-00-of-01".into()]).is_empty());
        assert!(all_rule_lists("v2-", &[]).is_empty());
    }

    #[test] fn blocks_listed_third_party_script() {
        let s = Shields::from_list(LIST);
        assert!(s.should_block("https://ads.example.com/x.js", "https://news.site/", "script"));
    }
    #[test] fn exception_rule_wins() {
        let s = Shields::from_list(LIST);
        assert!(!s.should_block("https://ads.example.com/allowed.js", "https://news.site/", "script"));
    }
    #[test] fn never_blocks_top_level_document() {
        let s = Shields::from_list(LIST);
        assert!(!s.should_block("https://ads.example.com/", "https://ads.example.com/", "document"));
    }
    #[test] fn bad_url_is_not_blocked() { assert!(!Shields::from_list(LIST).should_block("not a url", "", "script")); }
    #[test] fn bundled_lists_block_a_known_tracker() {
        let t = std::time::Instant::now();
        let s = Shields::bundled();
        eprintln!("Shields::bundled() built in {:?}", t.elapsed());
        assert!(s.should_block("https://www.google-analytics.com/analytics.js", "https://example.com/", "script"));
        assert!(!s.should_block("https://example.com/app.js", "https://example.com/", "script"));
    }
    #[test] fn https_upgrade_cases() {
        assert_eq!(https_upgrade("http://example.com/a?b=1").as_deref(), Some("https://example.com/a?b=1"));
        assert_eq!(https_upgrade("https://example.com/"), None);
        assert_eq!(https_upgrade("http://localhost:3000/"), None);
        assert_eq!(https_upgrade("http://192.168.1.1/"), None);
        assert_eq!(https_upgrade("http://[::1]:8080/"), None);
        assert_eq!(https_upgrade("http://printer.local/"), None);
        assert_eq!(https_upgrade("http://example.com:8080/"), None, "custom ports usually have no TLS");
        assert_eq!(https_upgrade("http://router/"), None, "single-label intranet hosts");
        assert_eq!(https_upgrade("garbage"), None);
    }
    #[test] fn upgrade_guard_lets_a_redirect_back_to_http_through() {
        let mut g = UpgradeGuard::default();
        assert_eq!(g.decide("http://shop.example/").as_deref(), Some("https://shop.example/"));
        // https://shop.example/ redirected back to http: let it load instead of looping.
        assert_eq!(g.decide("http://shop.example/"), None);
        // A different http page is upgraded again.
        assert_eq!(g.decide("http://news.example/").as_deref(), Some("https://news.example/"));
        assert_eq!(g.decide("https://news.example/"), None);
    }

    /// Applies the WebKit rules the way WebKit does: later ignore-previous-rules undoes earlier matches.
    fn webkit_upgrades(url: &str) -> bool {
        // WebKit matches canonical URLs (default port dropped, host lowercased).
        let url = &url::Url::parse(url).map(|u| u.to_string()).unwrap_or_else(|_| url.to_string());
        let rules: Vec<serde_json::Value> = serde_json::from_str(&https_upgrade_rules_json()).unwrap();
        let mut upgrade = false;
        for r in rules {
            let re = regex::Regex::new(r["trigger"]["url-filter"].as_str().unwrap()).unwrap();
            if re.is_match(url) {
                match r["action"]["type"].as_str().unwrap() {
                    "make-https" => upgrade = true,
                    "ignore-previous-rules" => upgrade = false,
                    other => panic!("unexpected action {other}"),
                }
            }
        }
        upgrade
    }
    #[test] fn webkit_https_rules_agree_with_https_upgrade() {
        for url in ["http://example.com/a?b=1", "https://example.com/", "http://localhost:3000/", "http://localhost/",
                    "http://192.168.1.1/", "http://10.0.0.2:8080/x", "http://[::1]:8080/", "http://printer.local/",
                    "http://example.com:8080/", "http://localhost.example.com/", "http://app.localhost/",
                    "http://router/", "http://nas:5000/", "http://example.com:80/"] {
            assert_eq!(webkit_upgrades(url), https_upgrade(url).is_some(), "{url}");
        }
    }
    #[test] fn content_blocking_json_is_valid_and_chunked() {
        let chunks = content_blocking_json(&[LIST]);
        assert!(!chunks.is_empty());
        for c in &chunks {
            let v: serde_json::Value = serde_json::from_str(c).unwrap();
            let a = v.as_array().unwrap();
            assert!(!a.is_empty() && a.len() <= 50_000);
            assert!(a[0]["trigger"]["url-filter"].is_string());
        }
    }
    #[test] fn bundled_lists_split_into_chunks_under_limit() {
        let chunks = content_blocking_json(&[EASYLIST, EASYPRIVACY]);
        let total: usize = chunks.iter().map(|c| serde_json::from_str::<Vec<serde_json::Value>>(c).unwrap().len()).sum();
        assert!(chunks.len() >= 2, "{} rules in {} chunks", total, chunks.len());
    }
}
