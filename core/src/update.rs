//! Self-update: which release is newer, and which of its files fits this computer.
//! Releases are read from the app's own repo (public since 2026-12-22). CI makes them pre-releases,
//! which GitHub's "latest" leaves out, so this asks for the newest release of any kind.

pub const LATEST_URL: &str = "https://api.github.com/repos/vx-edgar/WebCorner/releases?per_page=1";
const DOWNLOADS: &str = "https://github.com/vx-edgar/WebCorner/releases/download/";

/// "0.1.10" > "0.1.9": compared number by number, a leading "v" ignored.
pub fn newer(latest: &str, current: &str) -> bool {
    let nums = |v: &str| v.trim_start_matches('v').split('.').map(|n| n.parse::<u64>().unwrap_or(0)).collect::<Vec<_>>();
    nums(latest) > nums(current)
}

/// From GitHub's latest-release JSON: its version and the download for this OS ("windows"/"macos")
/// and arch ("x86_64"/"aarch64"), only when it is newer than `current`.
pub fn pick(json: &str, os: &str, arch: &str, current: &str) -> Option<(String, String)> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let v = if v.is_array() { v.get(0)? } else { &v }; // the releases list, newest first
    let tag = v.get("tag_name")?.as_str()?;
    if !newer(tag, current) {
        return None;
    }
    let ending = match (os, arch) {
        ("windows", _) => "_x64-setup.exe",
        ("macos", "aarch64") => "_aarch64.dmg",
        ("macos", _) => "_x64.dmg",
        _ => return None,
    };
    let url = v.get("assets")?.as_array()?.iter().find(|a| a.get("name").and_then(|n| n.as_str()).is_some_and(|n| n.ends_with(ending)))?.get("browser_download_url")?.as_str()?;
    // Only GitHub's own download host: the file gets run as an installer.
    url.starts_with(DOWNLOADS).then(|| (tag.trim_start_matches('v').to_string(), url.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_as_numbers() {
        assert!(newer("v0.1.10", "0.1.9"));
        assert!(!newer("0.1.9", "0.1.9"));
        assert!(!newer("0.1.8", "0.1.9"));
        assert!(newer("0.2.0", "0.1.99"));
    }

    #[test]
    fn picks_this_computers_file_only_when_newer() {
        let base = "https://github.com/vx-edgar/WebCorner/releases/download/v0.1.11/";
        let json = format!(r#"{{"tag_name":"v0.1.11","assets":[{{"name":"WebPad_0.1.11_x64-setup.exe","browser_download_url":"{base}WebPad_0.1.11_x64-setup.exe"}},{{"name":"WebPad_0.1.11_aarch64.dmg","browser_download_url":"{base}WebPad_0.1.11_aarch64.dmg"}}]}}"#);
        assert_eq!(pick(&json, "windows", "x86_64", "0.1.10"), Some(("0.1.11".into(), format!("{base}WebPad_0.1.11_x64-setup.exe"))));
        assert_eq!(pick(&json, "macos", "aarch64", "0.1.10").map(|p| p.1), Some(format!("{base}WebPad_0.1.11_aarch64.dmg")));
        assert_eq!(pick(&json, "macos", "x86_64", "0.1.10"), None); // no Intel file in this release
        assert_eq!(pick(&json, "windows", "x86_64", "0.1.11"), None);
        assert_eq!(pick(&format!("[{json}]"), "windows", "x86_64", "0.1.10").map(|p| p.0), Some("0.1.11".into()), "the releases list");
        assert_eq!(pick(&json.replace("github.com/vx-edgar", "evil.example"), "windows", "x86_64", "0.1.10"), None);
    }
}
