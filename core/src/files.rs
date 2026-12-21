//! Small file helpers.
use std::path::{Path, PathBuf};

/// `dir/name`, or `dir/name (1).ext`, `(2)` … if taken.
pub fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let p = Path::new(name);
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("download");
    let ext = p.extension().and_then(|s| s.to_str()).map(|e| format!(".{e}")).unwrap_or_default();
    (1..).map(|n| dir.join(format!("{stem} ({n}){ext}"))).find(|c| !c.exists()).expect("unbounded")
}

#[cfg(test)]
mod tests {
    use super::unique_path;

    #[test]
    fn unique_path_appends_counter() {
        let d = tempfile::tempdir().unwrap();
        let d = d.path();
        assert_eq!(unique_path(d, "a.pdf"), d.join("a.pdf"));
        std::fs::write(d.join("a.pdf"), "").unwrap();
        assert_eq!(unique_path(d, "a.pdf"), d.join("a (1).pdf"));
        std::fs::write(d.join("a (1).pdf"), "").unwrap();
        assert_eq!(unique_path(d, "a.pdf"), d.join("a (2).pdf"));
        std::fs::write(d.join("noext"), "").unwrap();
        assert_eq!(unique_path(d, "noext"), d.join("noext (1)"));
    }
}
