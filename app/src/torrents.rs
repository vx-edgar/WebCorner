//! Torrents and magnet links, on the rqbit engine. Each torrent stops uploading once its files are
//! complete (Edgar's choice), so nothing seeds after a download finishes.
use drift_core::download::DownloadId;
use librqbit::api::TorrentIdOrHash;
use librqbit::{AddTorrent, AddTorrentOptions, Session, SessionOptions, SessionPersistenceConfig, TorrentStatsState};
use std::path::{Path, PathBuf};
use std::sync::Arc;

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

pub struct Torrents {
    rt: tokio::runtime::Runtime,
    session: Option<Arc<Session>>,
    state_dir: PathBuf,
}

impl Torrents {
    /// Resumes earlier torrents if there are any; otherwise the engine starts with the first torrent.
    pub fn load(state_dir: PathBuf) -> Torrents {
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().expect("tokio runtime");
        let mut t = Torrents { rt, session: None, state_dir };
        if t.state_dir.is_dir() {
            t.session();
        }
        t
    }

    fn session(&mut self) -> Option<Arc<Session>> {
        if self.session.is_none() {
            let opts = SessionOptions {
                persistence: Some(SessionPersistenceConfig::Json { folder: Some(self.state_dir.clone()) }),
                fastresume: true,
                ..Default::default()
            };
            let out = directories::UserDirs::new().and_then(|d| d.download_dir().map(PathBuf::from)).unwrap_or_else(|| PathBuf::from("."));
            match self.rt.block_on(Session::new_with_opts(out, opts)) {
                Ok(s) => self.session = Some(s),
                Err(e) => eprintln!("webpad: torrent engine failed to start: {e:#}"),
            }
        }
        self.session.clone()
    }

    /// Start a magnet link, a .torrent URL or a .torrent file on disk, saving into `folder`.
    pub fn add(&mut self, url: &str, folder: &Path) {
        let Some(s) = self.session() else { return };
        let opts = AddTorrentOptions { output_folder: Some(folder.to_string_lossy().into_owned()), overwrite: true, ..Default::default() };
        let url = url.to_string();
        self.rt.spawn(async move {
            let add = match AddTorrent::from_cli_argument(&url) {
                Ok(a) => a,
                Err(e) => return eprintln!("webpad: not a torrent: {e:#}"),
            };
            if let Err(e) = s.add_torrent(add, Some(opts)).await {
                eprintln!("webpad: could not add torrent: {e:#}");
            }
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
        Some(h.output_folder().join(h.name()?))
    }

    pub fn active(&self) -> usize {
        self.rows().iter().filter(|r| r["status"] == "running").count()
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
                        self.rt.spawn(async move { s.pause(&h).await });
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
    fn ids_round_trip_and_stay_apart_from_downloads() {
        assert_eq!(torrent_id(row_id(7)), Some(7));
        assert!(!Torrents::owns(uuid::Uuid::new_v4()));
        assert!(is_torrent("magnet:?xt=urn:btih:abc", ""));
        assert!(is_torrent("https://x.org/a", "Ubuntu.TORRENT"));
        assert!(!is_torrent("https://x.org/a.zip", "a.zip"));
    }
}
