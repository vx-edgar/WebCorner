//! Torrents and magnet links, on the rqbit engine. Each torrent stops uploading once its files are
//! complete (Edgar's choice), so nothing seeds after a download finishes.
use crate::UserEvent;
use drift_core::download::DownloadId;
use librqbit::api::TorrentIdOrHash;
use librqbit::{AddTorrent, AddTorrentOptions, AddTorrentResponse, Session, SessionOptions, SessionPersistenceConfig, TorrentStatsState};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tao::event_loop::EventLoopProxy;

/// Torrent rows share the downloads list, so their ids live in the downloads' id space under this tag.
const TAG: u64 = 0x7477_6562_7061_6421;

pub fn row_id(id: usize) -> DownloadId {
    uuid::Uuid::from_u64_pair(TAG, id as u64)
}

fn torrent_id(id: DownloadId) -> Option<usize> {
    let (tag, n) = id.as_u64_pair();
    (tag == TAG).then_some(n as usize)
}

pub fn is_torrent(url: &str, name: &str) -> bool {
    url.starts_with("magnet:") || name.to_ascii_lowercase().ends_with(".torrent")
}

/// The folder a torrent gets: the magnet link's name, or the .torrent file's.
fn folder_name(url: &str) -> String {
    let u = url::Url::parse(url).ok();
    let name = match u.as_ref().map(|u| u.scheme()) {
        Some("magnet") => u.and_then(|u| u.query_pairs().find(|(k, _)| k == "dn").map(|(_, v)| v.into_owned())),
        Some("http" | "https") => u.and_then(|u| u.path_segments()?.next_back().map(crate::percent_decode)),
        _ => Path::new(url).file_name().map(|n| n.to_string_lossy().into_owned()),
    }
    .unwrap_or_default();
    let name = drift_core::files::safe_name(&name);
    let stem = if name.to_ascii_lowercase().ends_with(".torrent") { &name[..name.len() - 8] } else { &name };
    if stem.is_empty() { "Torrent".into() } else { stem.into() }
}

pub struct Torrents {
    rt: tokio::runtime::Runtime,
    session: Option<Arc<Session>>,
    state_dir: PathBuf,
    proxy: EventLoopProxy<UserEvent>,
    /// Running torrents, and when they were counted.
    counted: Option<(Instant, usize)>,
}

impl Torrents {
    /// Resumes earlier torrents if there are any; otherwise the engine starts with the first torrent.
    pub fn load(state_dir: PathBuf, proxy: EventLoopProxy<UserEvent>) -> Torrents {
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().expect("tokio runtime");
        let mut t = Torrents { rt, session: None, state_dir, proxy, counted: None };
        if t.state_dir.is_dir() {
            if let Err(e) = t.session() {
                eprintln!("webpad: {e}");
            }
        }
        t
    }

    fn session(&mut self) -> Result<Arc<Session>, String> {
        if let Some(s) = &self.session {
            return Ok(s.clone());
        }
        let opts = SessionOptions {
            persistence: Some(SessionPersistenceConfig::Json { folder: Some(self.state_dir.clone()) }),
            fastresume: true,
            ..Default::default()
        };
        let out = directories::UserDirs::new().and_then(|d| d.download_dir().map(PathBuf::from)).unwrap_or_else(|| PathBuf::from("."));
        let s = self.rt.block_on(Session::new_with_opts(out, opts)).map_err(|e| format!("the torrent engine didn't start: {e:#}"))?;
        self.session = Some(s.clone());
        Ok(s)
    }

    /// Start a magnet link, a .torrent URL or a .torrent file on disk, saving into `folder`.
    pub fn add(&mut self, url: &str, folder: &Path) {
        let name = folder_name(url);
        let proxy = self.proxy.clone();
        let failed = {
            let name = name.clone();
            move |e: String| {
                let _ = proxy.send_event(UserEvent::Failed(name, e));
            }
        };
        let s = match self.session() {
            Ok(s) => s,
            Err(e) => return failed(e),
        };
        // Its own new folder: the engine writes over files of the same name, and Cancel deletes them.
        let folder = drift_core::files::unique_path(folder, &name);
        if let Err(e) = std::fs::create_dir_all(&folder) {
            return failed(e.to_string());
        }
        let opts = AddTorrentOptions { output_folder: Some(folder.to_string_lossy().into_owned()), overwrite: true, ..Default::default() };
        let url = url.to_string();
        self.rt.spawn(async move {
            let added = match AddTorrent::from_cli_argument(&url) {
                Ok(add) => s.add_torrent(add, Some(opts)).await,
                Err(e) => Err(e),
            };
            let error = match added {
                Ok(AddTorrentResponse::AlreadyManaged(..)) => "it's already in the list".into(),
                Ok(_) => return,
                Err(e) => format!("{e:#}"),
            };
            let _ = std::fs::remove_dir(&folder); // only if empty
            failed(error);
        });
    }

    pub fn owns(id: DownloadId) -> bool {
        torrent_id(id).is_some()
    }

    fn handle(&self, id: DownloadId) -> Option<(Arc<Session>, Arc<librqbit::ManagedTorrent>)> {
        let s = self.session.clone()?;
        let h = s.get(TorrentIdOrHash::Id(torrent_id(id)?))?;
        Some((s, h))
    }

    pub fn pause(&self, id: DownloadId) {
        if let Some((s, h)) = self.handle(id) {
            self.rt.spawn(async move { s.pause(&h).await });
        }
    }

    pub fn resume(&self, id: DownloadId) {
        if let Some((s, h)) = self.handle(id).filter(|(_, h)| !h.stats().finished) {
            self.rt.spawn(async move { s.unpause(&h).await });
        }
    }

    /// Drop it from the list; an unfinished torrent's partial files go too.
    pub fn remove(&self, id: DownloadId) {
        if let Some((s, h)) = self.handle(id) {
            let partial = !h.stats().finished;
            self.rt.spawn(async move { s.delete(TorrentIdOrHash::Id(h.id()), partial).await });
        }
    }

    pub fn path(&self, id: DownloadId) -> Option<PathBuf> {
        let (_, h) = self.handle(id)?;
        // One file: that file. Several: their folder (before 0.1.33, the folder they were put in loose).
        let file = h.output_folder().join(h.name()?);
        Some(if file.exists() { file } else { h.output_folder().to_path_buf() })
    }

    /// How many are running, counted at most twice a second: this is asked at every tick.
    pub fn active(&mut self) -> usize {
        if let Some((_, n)) = self.counted.filter(|(at, _)| at.elapsed() < Duration::from_millis(500)) {
            return n;
        }
        let n = self.rows().iter().filter(|r| r["status"] == "running").count();
        self.counted = Some((Instant::now(), n));
        n
    }

    /// Rows in the downloads list's shape. Also where finished torrents stop sharing.
    pub fn rows(&self) -> Vec<serde_json::Value> {
        let Some(s) = &self.session else { return Vec::new() };
        s.with_torrents(|it| {
            it.map(|(id, h)| {
                let st = h.stats();
                let status = if st.error.is_some() {
                    "failed"
                } else if st.finished {
                    if !matches!(st.state, TorrentStatsState::Paused) {
                        let (s, h) = (s.clone(), h.clone());
                        self.rt.spawn(async move {
                            for f in h.with_metadata(|m| m.file_infos.iter().map(|f| f.relative_filename.clone()).collect::<Vec<_>>()).unwrap_or_default() {
                                crate::downloads::mark_from_web(&h.output_folder().join(f));
                            }
                            s.pause(&h).await
                        });
                    }
                    "done"
                } else if matches!(st.state, TorrentStatsState::Paused) {
                    "paused"
                } else {
                    "running"
                };
                let live = st.live.as_ref();
                serde_json::json!({
                    "id": row_id(id),
                    "name": h.name().unwrap_or_else(|| "Magnet link (finding files…)".into()),
                    "received": st.progress_bytes,
                    "total": st.total_bytes,
                    "status": status,
                    "error": st.error,
                    "speed": live.map_or(0.0, |l| (l.download_speed.mbps * 1048576.0).round()),
                    "conns": live.map_or(0, |l| l.snapshot.peer_stats.live),
                    "peers": true,
                })
            })
            .collect()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_torrents_folder_is_named_after_it() {
        assert_eq!(folder_name("magnet:?xt=urn:btih:abc&dn=Big+Buck%20Bunny"), "Big Buck Bunny");
        assert_eq!(folder_name("magnet:?xt=urn:btih:abc&dn=..%2F..%2Fx"), "x");
        assert_eq!(folder_name("magnet:?xt=urn:btih:abc"), "Torrent");
        assert_eq!(folder_name("https://x.org/a/ubuntu%2024.torrent?k=1"), "ubuntu 24");
        assert_eq!(folder_name("/home/e/My Film.TORRENT"), "My Film");
    }

    #[test]
    fn ids_round_trip_and_stay_apart_from_downloads() {
        assert_eq!(torrent_id(row_id(7)), Some(7));
        assert!(!Torrents::owns(uuid::Uuid::new_v4()));
        assert!(is_torrent("magnet:?xt=urn:btih:abc", ""));
        assert!(is_torrent("https://x.org/a", "Ubuntu.TORRENT"));
        assert!(!is_torrent("https://x.org/a.zip", "a.zip"));
    }
}
