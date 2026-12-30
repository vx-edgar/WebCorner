//! Self-update: which release is newer, and which of its files fits this computer.
//! Releases are read from the app's own repo (public since 2026-12-22). CI makes them pre-releases,
//! which GitHub's "latest" leaves out, so this reads the list. A beta is known by its name: v0.1.36-beta.1.

pub const LATEST_URL: &str = "https://api.github.com/repos/vx-edgar/WebCorner/releases?per_page=30";
const DOWNLOADS: &str = "https://github.com/vx-edgar/WebCorner/releases/download/";

pub fn is_beta(version: &str) -> bool {
    version.contains('-')
}

/// Sorts versions, a leading "v" ignored: 0.1.9 < 0.1.10-beta.1 < 0.1.10-beta.2 < 0.1.10.
fn order(version: &str) -> (Vec<u64>, u64) {
    let v = version.trim_start_matches('v');
    let (main, beta) = v.split_once('-').map_or((v, u64::MAX), |(m, b)| (m, b.rsplit('.').next().and_then(|n| n.parse().ok()).unwrap_or(0)));
    (main.split('.').map(|n| n.parse().unwrap_or(0)).collect(), beta)
}

/// From GitHub's releases list: the newest version newer than `current` with a file for this OS
/// ("windows"/"macos") and arch ("x86_64"/"aarch64"), and that file. Beta versions only with `betas`.
pub fn pick(json: &str, os: &str, arch: &str, current: &str, betas: bool) -> Option<(String, String)> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let ending = match (os, arch) {
        ("windows", _) => "_x64-setup.exe",
        ("macos", "aarch64") => "_aarch64.dmg",
        ("macos", _) => "_x64.dmg",
        _ => return None,
    };
    let file = |r: &serde_json::Value| {
        let tag = r.get("tag_name")?.as_str()?;
        let url = r.get("assets")?.as_array()?.iter().find(|a| a.get("name").and_then(|n| n.as_str()).is_some_and(|n| n.ends_with(ending)))?.get("browser_download_url")?.as_str()?;
        // Only GitHub's own download host: the file gets run as an installer.
        url.starts_with(DOWNLOADS).then(|| (tag.trim_start_matches('v').to_string(), url.to_string()))
    };
    v.as_array()?.iter().filter_map(file).filter(|(ver, _)| (betas || !is_beta(ver)) && order(ver) > order(current)).max_by_key(|(ver, _)| order(ver))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_as_numbers() {
        let up = ["0.1.8", "v0.1.9", "0.1.10-beta.1", "0.1.10-beta.2", "0.1.10-beta.10", "v0.1.10", "0.1.99", "0.2.0"];
        assert!(up.windows(2).all(|w| order(w[0]) < order(w[1])));
        assert_eq!(order("v0.1.9"), order("0.1.9"));
    }

    #[test]
    fn betas_only_for_those_who_want_them() {
        let list = |tags: &[&str]| {
            let one = |t: &&str| serde_json::json!({"tag_name": t, "prerelease": true, "assets": [{"name": format!("WebPad_{}_x64-setup.exe", &t[1..]), "browser_download_url": format!("{DOWNLOADS}{t}/WebPad_{}_x64-setup.exe", &t[1..])}]});
            serde_json::Value::from(tags.iter().map(one).collect::<Vec<_>>()).to_string()
        };
        let pick = |tags: &[&str], current, betas| super::pick(&list(tags), "windows", "x86_64", current, betas).map(|p| p.0);
        let some = |v: &str| Some(v.to_string());
        let tags = ["v0.1.37-beta.1", "v0.1.36", "v0.1.36-beta.2", "v0.1.35"];
        assert_eq!(pick(&tags, "0.1.35", false), some("0.1.36"));
        assert_eq!(pick(&tags, "0.1.35", true), some("0.1.37-beta.1"));
        assert_eq!(pick(&tags, "0.1.36-beta.2", false), some("0.1.36"), "a beta gives way to its release");
        assert_eq!(pick(&tags[2..], "0.1.35", false), None);
        assert_eq!(pick(&tags[2..], "0.1.36-beta.1", true), some("0.1.36-beta.2"));
        assert_eq!(pick(&tags[2..], "0.1.36-beta.1", false), None, "never back to an older one");
        assert_eq!(pick(&["v0.1.36", "v0.1.37-beta.1"], "0.1.35", true), some("0.1.37-beta.1"), "whatever the order of the list");
    }

    #[test]
    fn picks_this_computers_file_only_when_newer() {
        let base = "https://github.com/vx-edgar/WebCorner/releases/download/v0.1.11/";
        let json = format!(r#"[{{"tag_name":"v0.1.11","assets":[{{"name":"WebPad_0.1.11_x64-setup.exe","browser_download_url":"{base}WebPad_0.1.11_x64-setup.exe"}},{{"name":"WebPad_0.1.11_aarch64.dmg","browser_download_url":"{base}WebPad_0.1.11_aarch64.dmg"}}]}}]"#);
        assert_eq!(pick(&json, "windows", "x86_64", "0.1.10", false), Some(("0.1.11".into(), format!("{base}WebPad_0.1.11_x64-setup.exe"))));
        assert_eq!(pick(&json, "macos", "aarch64", "0.1.10", false).map(|p| p.1), Some(format!("{base}WebPad_0.1.11_aarch64.dmg")));
        assert_eq!(pick(&json, "macos", "x86_64", "0.1.10", false), None); // no Intel file in this release
        assert_eq!(pick(&json, "windows", "x86_64", "0.1.11", false), None);
        assert_eq!(pick(&json.replace("github.com/vx-edgar", "evil.example"), "windows", "x86_64", "0.1.10", false), None);
    }
}
