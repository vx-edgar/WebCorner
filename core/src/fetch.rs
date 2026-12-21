//! The download engine: fetches a Download's parts in parallel with byte ranges, writing each
//! straight into its place in the file. Blocking; run it on its own thread.
use crate::download::{content_range_total, Download, Part, OPEN_END};
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36";

#[derive(Debug, PartialEq)]
pub enum Outcome {
    /// Every part is on disk, or `stop` was set.
    Finished,
    /// The site wants the browser (a sign-in page, refused request): let the web view download it.
    HandBack,
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_body(Some(Duration::from_secs(60)))
        .http_status_as_error(false)
        .user_agent(UA)
        // The OS's own TLS (SChannel, Secure Transport): its certificate store, no C crypto to build.
        .tls_config(ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls).build())
        .build()
        .into()
}

pub fn run(shared: &Mutex<Download>, stop: &AtomicBool) -> Result<Outcome, String> {
    let agent = agent();
    let (url, fresh) = {
        let d = shared.lock().unwrap();
        (d.url.clone(), d.parts.is_empty())
    };
    if fresh {
        // One byte asks the size and whether ranges work, without fetching the file.
        let r = agent.get(&url).header("Range", "bytes=0-0").header("Accept-Encoding", "identity").call().map_err(|e| e.to_string())?;
        let status = r.status().as_u16();
        let header = |n: &str| r.headers().get(n).and_then(|v| v.to_str().ok()).map(str::to_string);
        let html = header("content-type").is_some_and(|t| t.starts_with("text/html"));
        if !(200..300).contains(&status) || html {
            return Ok(Outcome::HandBack);
        }
        let (total, ranges) = if status == 206 {
            (header("content-range").as_deref().and_then(content_range_total), true)
        } else {
            (header("content-length").and_then(|v| v.parse().ok()), false)
        };
        shared.lock().unwrap().plan(total, ranges);
    }

    let (path, parts, total, ranges) = {
        let d = shared.lock().unwrap();
        (d.path.clone(), d.parts.clone(), d.total, d.ranges)
    };
    prepare_file(&path, total, ranges, parts.iter().any(|p| p.done > 0))?;
    std::thread::scope(|s| {
        let handles: Vec<_> = parts
            .iter()
            .enumerate()
            .filter(|(_, p)| !p.complete())
            .map(|(i, p)| {
                let (agent, url, path, p) = (&agent, &url, &path, *p);
                s.spawn(move || fetch_part(agent, url, path, p, ranges, i, shared, stop))
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap_or_else(|_| Err("crashed".into()))).collect::<Result<Vec<()>, String>>()
    })?;
    Ok(Outcome::Finished)
}

/// The file at its full size, ready for parts to write anywhere in it. Keeps what's there when resuming.
fn prepare_file(path: &Path, total: Option<u64>, ranges: bool, resuming: bool) -> Result<(), String> {
    let keep = resuming && ranges && path.exists();
    let f = OpenOptions::new().create(true).write(true).truncate(!keep).open(path).map_err(|e| e.to_string())?;
    if let (Some(t), false) = (total, keep) {
        f.set_len(t).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn fetch_part(agent: &ureq::Agent, url: &str, path: &Path, p: Part, ranges: bool, i: usize, shared: &Mutex<Download>, stop: &AtomicBool) -> Result<(), String> {
    let from = p.start + p.done;
    let mut req = agent.get(url).header("Accept-Encoding", "identity");
    if ranges {
        req = req.header("Range", &format!("bytes={from}-{}", p.end - 1));
    }
    let r = req.call().map_err(|e| e.to_string())?;
    let want = if ranges { 206 } else { 200 };
    if r.status().as_u16() != want {
        return Err(format!("the server answered {}", r.status()));
    }
    let mut f: File = OpenOptions::new().write(true).open(path).map_err(|e| e.to_string())?;
    f.seek(SeekFrom::Start(from)).map_err(|e| e.to_string())?;
    let mut body = r.into_body().into_reader();
    let mut buf = vec![0u8; 64 * 1024];
    let mut at = from;
    loop {
        if stop.load(Ordering::Relaxed) {
            return Ok(());
        }
        let n = body.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        // Never write past this part's end, whatever the server sends.
        let n = if p.end == OPEN_END { n } else { n.min((p.end - at) as usize) };
        f.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        at += n as u64;
        shared.lock().unwrap().parts[i].done += n as u64;
        if p.end != OPEN_END && at >= p.end {
            break;
        }
    }
    if p.end != OPEN_END && at < p.end {
        return Err("the connection closed early".into());
    }
    if p.end == OPEN_END {
        // Size now known: mark the single part complete.
        let mut d = shared.lock().unwrap();
        d.parts[i].end = at;
        d.total = Some(at);
    }
    Ok(())
}


/// One plain GET saved to `path` (through a temporary file, so a broken fetch leaves nothing behind).
pub fn get_file(url: &str, path: &Path) -> Result<(), String> {
    let mut res = agent().get(url).call().map_err(|e| e.to_string())?;
    if !res.status().is_success() {
        return Err(format!("{url}: HTTP {}", res.status()));
    }
    let tmp = path.with_extension("part");
    let mut f = File::create(&tmp).map_err(|e| e.to_string())?;
    std::io::copy(&mut res.body_mut().as_reader(), &mut f).map_err(|e| e.to_string())?;
    drop(f);
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::download::Status;
    use std::io::BufRead;
    use std::net::TcpListener;
    use std::sync::Arc;

    /// A tiny HTTP server for `body`: honours `Range` when `ranges`, else always sends it whole.
    fn serve(body: Arc<Vec<u8>>, ranges: bool, html: bool) -> String {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        std::thread::spawn(move || {
            for s in l.incoming().flatten() {
                let body = body.clone();
                std::thread::spawn(move || {
                    let mut r = std::io::BufReader::new(s.try_clone().unwrap());
                    let mut range = None;
                    loop {
                        let mut line = String::new();
                        if r.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                            break;
                        }
                        if let Some(v) = line.to_ascii_lowercase().strip_prefix("range: bytes=") {
                            let (a, b) = v.trim().split_once('-').unwrap();
                            range = Some((a.parse::<usize>().unwrap(), b.parse::<usize>().unwrap()));
                        }
                    }
                    let ct = if html { "text/html" } else { "application/octet-stream" };
                    let mut s = s;
                    match range.filter(|_| ranges) {
                        Some((a, b)) => {
                            let part = &body[a..=b];
                            write!(s, "HTTP/1.1 206 Partial Content\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nContent-Range: bytes {a}-{b}/{}\r\nConnection: close\r\n\r\n", part.len(), body.len()).unwrap();
                            let _ = s.write_all(part);
                        }
                        None => {
                            write!(s, "HTTP/1.1 200 OK\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).unwrap();
                            let _ = s.write_all(&body);
                        }
                    }
                });
            }
        });
        format!("http://{addr}/file.bin")
    }

    fn data(n: usize) -> Arc<Vec<u8>> {
        Arc::new((0..n).map(|i| (i * 7 % 251) as u8).collect())
    }

    #[test]
    fn parallel_ranges_rebuild_the_file_exactly() {
        let body = data(5 * crate::download::MIN_PART as usize + 12345);
        let dir = tempfile::tempdir().unwrap();
        let d = Mutex::new(Download::new(&serve(body.clone(), true, false), dir.path().join("f.bin")));
        assert_eq!(run(&d, &AtomicBool::new(false)), Ok(Outcome::Finished));
        let d = d.into_inner().unwrap();
        assert_eq!(d.parts.len(), 5, "one connection per MiB, up to the cap");
        assert!(d.ranges && d.parts.iter().all(Part::complete));
        assert_eq!(std::fs::read(&d.path).unwrap(), *body);
    }

    #[test]
    fn resumes_from_saved_progress() {
        let body = data(3 * crate::download::MIN_PART as usize);
        let dir = tempfile::tempdir().unwrap();
        let mut d = Download::new(&serve(body.clone(), true, false), dir.path().join("f.bin"));
        d.plan(Some(body.len() as u64), true);
        // First 1000 bytes of each part already on disk; the rest of the file is junk.
        let mut f = vec![0xEEu8; body.len()];
        for p in &mut d.parts {
            p.done = 1000;
            let s = p.start as usize;
            f[s..s + 1000].copy_from_slice(&body[s..s + 1000]);
        }
        std::fs::write(&d.path, &f).unwrap();
        d.prepare_resume();
        let d = Mutex::new(d);
        assert_eq!(run(&d, &AtomicBool::new(false)), Ok(Outcome::Finished));
        assert_eq!(std::fs::read(&d.into_inner().unwrap().path).unwrap(), *body);
    }

    #[test]
    fn server_without_ranges_uses_one_connection() {
        let body = data(3 * crate::download::MIN_PART as usize);
        let dir = tempfile::tempdir().unwrap();
        let d = Mutex::new(Download::new(&serve(body.clone(), false, false), dir.path().join("f.bin")));
        assert_eq!(run(&d, &AtomicBool::new(false)), Ok(Outcome::Finished));
        let d = d.into_inner().unwrap();
        assert_eq!((d.ranges, d.parts.len()), (false, 1));
        assert_eq!(std::fs::read(&d.path).unwrap(), *body);
        assert_eq!(d.status, Status::Running, "the caller sets the final status");
    }

    #[test]
    fn html_page_is_handed_back_to_the_browser() {
        let dir = tempfile::tempdir().unwrap();
        let d = Mutex::new(Download::new(&serve(data(100), true, true), dir.path().join("f.bin")));
        assert_eq!(run(&d, &AtomicBool::new(false)), Ok(Outcome::HandBack));
        assert!(!dir.path().join("f.bin").exists());
    }

    #[test]
    fn stop_leaves_progress_to_resume() {
        let body = data(4 * crate::download::MIN_PART as usize);
        let dir = tempfile::tempdir().unwrap();
        let d = Mutex::new(Download::new(&serve(body, true, false), dir.path().join("f.bin")));
        assert_eq!(run(&d, &AtomicBool::new(true)), Ok(Outcome::Finished));
        let d = d.into_inner().unwrap();
        assert!(!d.parts.is_empty() && !d.parts.iter().all(Part::complete));
    }
}
