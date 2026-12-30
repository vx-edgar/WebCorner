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

/// A file or folder name from an address or a link: no path parts or characters Windows refuses.
pub fn safe_name(name: &str) -> String {
    let n: String = name.chars().filter(|c| !matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') && !c.is_control()).take(120).collect();
    n.trim_matches(['.', ' ']).to_string()
}

/// `src` copied to `dest`. Copying a file onto itself would empty it, so that does nothing.
pub fn copy(src: &Path, dest: &Path) -> std::io::Result<()> {
    let src = src.canonicalize()?;
    if dest.canonicalize().is_ok_and(|d| d == src) {
        return Ok(());
    }
    std::fs::copy(&src, dest).map(|_| ())
}

/// Deletes the files in `dir` whose names aren't in `keep`. Folders stay.
pub fn clean_dir(dir: &Path, keep: &[std::ffi::OsString]) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if !keep.contains(&e.file_name()) && e.file_type().is_ok_and(|t| t.is_file()) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_from_links_stay_in_their_folder() {
        assert_eq!(safe_name("../../etc/passwd"), "etcpasswd");
        assert_eq!(safe_name("C:\\x: a?.iso "), "Cx a.iso");
        assert_eq!(safe_name(".."), "");
    }

    #[test]
    fn copying_a_file_onto_itself_keeps_it() {
        let d = tempfile::tempdir().unwrap();
        let (a, b) = (d.path().join("a.pdf"), d.path().join("b.pdf"));
        std::fs::write(&a, "hello").unwrap();
        copy(&a, &a).unwrap();
        copy(&a, &d.path().join(".").join("a.pdf")).unwrap();
        assert_eq!(std::fs::read(&a).unwrap(), b"hello");
        copy(&a, &b).unwrap();
        assert_eq!(std::fs::read(&b).unwrap(), b"hello");
        assert!(copy(&d.path().join("gone"), &b).is_err());
        assert_eq!(std::fs::read(&b).unwrap(), b"hello");
    }

    #[test]
    fn clean_dir_keeps_open_files() {
        let d = tempfile::tempdir().unwrap();
        for n in ["open.pdf", "old.pdf"] {
            std::fs::write(d.path().join(n), "x").unwrap();
        }
        clean_dir(d.path(), &["open.pdf".into()]);
        assert!(d.path().join("open.pdf").exists() && !d.path().join("old.pdf").exists());
        clean_dir(&d.path().join("missing"), &[]);
    }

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
