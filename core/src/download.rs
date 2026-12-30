//! Downloads Drift fetches itself: a file split into byte ranges fetched in parallel,
//! with progress kept so a paused or interrupted download carries on where it stopped.
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub type DownloadId = uuid::Uuid;

/// Most connections per file (Edgar asked for more than 8).
pub const MAX_CONNS: usize = 16;
/// Parts smaller than this aren't worth another connection.
pub const MIN_PART: u64 = 1 << 20;
/// `end` of the single part of a download whose size is unknown.
pub const OPEN_END: u64 = u64::MAX;

/// Bytes `start..end` of the file, of which the first `done` are on disk.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Part {
    pub start: u64,
    pub end: u64,
    pub done: u64,
}

impl Part {
    pub fn complete(&self) -> bool {
        self.end != OPEN_END && self.start + self.done >= self.end
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Running,
    Paused,
    Done,
    Failed,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Download {
    pub id: DownloadId,
    pub url: String,
    pub path: PathBuf,
    /// Size in bytes, when the server said.
    pub total: Option<u64>,
    /// Whether the server serves byte ranges (more connections, resume).
    pub ranges: bool,
    /// Empty until the first request has told us the size.
    pub parts: Vec<Part>,
    pub status: Status,
    pub error: Option<String>,
    /// The server's mark for this version of the file (ETag, else its date), so a resume never joins two versions.
    #[serde(default)]
    pub version: Option<String>,
    /// A PDF fetched only to read in a tab: kept out of the list, opened when done.
    #[serde(default)]
    pub view_only: bool,
}

impl Download {
    pub fn new(url: &str, path: PathBuf) -> Self {
        Download { id: uuid::Uuid::new_v4(), url: url.into(), path, total: None, ranges: false, parts: Vec::new(), status: Status::Running, error: None, version: None, view_only: false }
    }

    pub fn received(&self) -> u64 {
        self.parts.iter().map(|p| p.done).sum()
    }

    /// Set the parts from what the first response told us.
    pub fn plan(&mut self, total: Option<u64>, ranges: bool) {
        self.total = total;
        self.ranges = ranges && total.is_some();
        self.parts = match (total, self.ranges) {
            (Some(t), true) => split(t, MAX_CONNS),
            (Some(t), false) => vec![Part { start: 0, end: t, done: 0 }],
            (None, _) => vec![Part { start: 0, end: OPEN_END, done: 0 }],
        };
    }

    /// Before resuming: without range support a partial file can't be continued, so start over.
    pub fn prepare_resume(&mut self) {
        if !self.ranges {
            self.parts.iter_mut().for_each(|p| p.done = 0);
        }
        self.status = Status::Running;
        self.error = None;
    }
}

/// `total` bytes in up to `conns` near-equal parts of at least MIN_PART each.
pub fn split(total: u64, conns: usize) -> Vec<Part> {
    let n = (total / MIN_PART).clamp(1, conns.max(1) as u64);
    let size = total.div_ceil(n).max(1);
    (0..n)
        .map(|i| Part { start: i * size, end: ((i + 1) * size).min(total), done: 0 })
        .filter(|p| p.start < p.end || total == 0)
        .collect()
}

/// Parse `Content-Range: bytes 0-0/1234` to the total size.
pub fn content_range_total(v: &str) -> Option<u64> {
    v.trim().strip_prefix("bytes ")?.rsplit('/').next()?.trim().parse().ok()
}

/// Downloads saved between runs: anything still running when Drift quit comes back paused.
pub fn restore(json: &str) -> Vec<Download> {
    let mut v: Vec<Download> = serde_json::from_str(json).unwrap_or_default();
    for d in &mut v {
        if d.status == Status::Running {
            d.status = Status::Paused;
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_covers_every_byte_once() {
        for total in [0, 1, MIN_PART - 1, MIN_PART, 3 * MIN_PART + 7, 100 * MIN_PART + 3] {
            let parts = split(total, MAX_CONNS);
            assert!(!parts.is_empty() && parts.len() <= MAX_CONNS, "{total}");
            assert_eq!(parts[0].start, 0);
            assert_eq!(parts.last().unwrap().end, total);
            for w in parts.windows(2) {
                assert_eq!(w[0].end, w[1].start, "{total}");
            }
        }
        assert_eq!(split(MIN_PART - 1, 8).len(), 1, "small files use one connection");
        assert_eq!(split(3 * MIN_PART, 8).len(), 3);
        assert_eq!(split(100 * MIN_PART, 8).len(), 8);
        assert_eq!(split(100 * MIN_PART, MAX_CONNS).len(), 16);
    }

    #[test]
    fn plan_and_resume() {
        let mut d = Download::new("https://x.com/f.zip", "f.zip".into());
        d.plan(Some(10 * MIN_PART), true);
        assert_eq!(d.parts.len(), 10);
        d.parts[0].done = 5;
        d.prepare_resume();
        assert_eq!(d.received(), 5, "ranged downloads keep their progress");

        d.plan(Some(10 * MIN_PART), false);
        assert_eq!(d.parts.len(), 1);
        d.parts[0].done = 5;
        d.prepare_resume();
        assert_eq!(d.received(), 0, "no ranges: start over");

        d.plan(None, true);
        assert!(!d.ranges, "ranges need a known size");
        assert_eq!(d.parts[0].end, OPEN_END);
        assert!(!d.parts[0].complete());
    }

    #[test]
    fn content_range() {
        assert_eq!(content_range_total("bytes 0-0/1234"), Some(1234));
        assert_eq!(content_range_total("bytes 0-0/*"), None);
        assert_eq!(content_range_total("nonsense"), None);
    }

    #[test]
    fn restore_pauses_running_downloads() {
        let mut d = Download::new("https://x.com/a", "a".into());
        let mut done = d.clone();
        done.status = Status::Done;
        d.status = Status::Running;
        let v = restore(&serde_json::to_string(&vec![d, done]).unwrap());
        assert_eq!(v[0].status, Status::Paused);
        assert_eq!(v[1].status, Status::Done);
        assert!(restore("garbage").is_empty());
    }
}
