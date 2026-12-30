//! Videos from web pages, through yt-dlp. On first use WebPad fetches yt-dlp, Deno (yt-dlp needs a
//! JavaScript runtime for YouTube) and, on Windows, ffmpeg (to join video and sound), into its data folder.
use crate::UserEvent;
use drift_core::download::DownloadId;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tao::event_loop::EventLoopProxy;

/// Video rows share the downloads list; their ids carry this tag (as torrents carry theirs).
const TAG: u64 = 0x7669_6465_6f70_6164;

#[derive(Default)]
struct Progress {
    name: String,
    received: u64,
    total: u64,
    speed: f64,
    status: &'static str,
    error: Option<String>,
    path: Option<PathBuf>,
}

struct Job {
    id: DownloadId,
    url: String,
    height: u32,
    dir: PathBuf,
    p: Arc<Mutex<Progress>>,
    child: Arc<Mutex<Option<Child>>>,
    stop: Arc<AtomicBool>,
    /// Removed from the list: its unfinished files go too.
    cancelled: Arc<AtomicBool>,
    /// Its unfinished files, until the video is complete.
    parts: PathBuf,
}

pub struct Videos {
    jobs: Vec<Job>,
    tools: PathBuf,
    proxy: EventLoopProxy<UserEvent>,
    next: u64,
}

#[cfg(windows)]
const TOOLS: &[(&str, &str, &str)] = &[
    ("yt-dlp.exe", "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe", ""),
    ("deno.exe", "https://github.com/denoland/deno/releases/latest/download/deno-x86_64-pc-windows-msvc.zip", "deno.exe"),
    ("ffmpeg.exe", "https://github.com/yt-dlp/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl.zip", "ffmpeg.exe"),
];
#[cfg(target_os = "macos")]
const TOOLS: &[(&str, &str, &str)] = &[
    ("yt-dlp", "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp_macos", ""),
    #[cfg(target_arch = "aarch64")]
    ("deno", "https://github.com/denoland/deno/releases/latest/download/deno-aarch64-apple-darwin.zip", "deno"),
    #[cfg(not(target_arch = "aarch64"))]
    ("deno", "https://github.com/denoland/deno/releases/latest/download/deno-x86_64-apple-darwin.zip", "deno"),
];
#[cfg(not(any(windows, target_os = "macos")))]
const TOOLS: &[(&str, &str, &str)] = &[("yt-dlp", "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp_linux", "")];

fn quiet(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: no console flashing up
    }
    cmd
}

/// Ends yt-dlp and what it started: it's a small starter with the real program (and ffmpeg) under it.
fn kill_tree(ch: &mut Child) {
    #[cfg(windows)]
    let _ = quiet(Command::new("taskkill").args(["/T", "/F", "/PID"]).arg(ch.id().to_string())).stdout(Stdio::null()).stderr(Stdio::null()).status();
    #[cfg(unix)]
    unsafe {
        libc::kill(-(ch.id() as i32), libc::SIGKILL); // its own group (`run`)
    }
}

/// YouTube changes often and old yt-dlps stop working: a new one this often.
const YTDLP_AGE: Duration = Duration::from_secs(14 * 24 * 3600);

fn older_than(p: &Path, age: Duration) -> bool {
    p.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|e| e > age))
}

/// Fetches whatever tool is missing, and a new yt-dlp when ours is old. `name` is the file in `dir`; a zip is unpacked with the OS's tar.
fn ensure_tools(dir: &Path) -> Result<(), String> {
    // One at a time: two videos started together would fetch into the same files.
    static FETCHING: Mutex<()> = Mutex::new(());
    let _one = FETCHING.lock().unwrap_or_else(|e| e.into_inner());
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    for (name, url, inner) in TOOLS {
        let dest = dir.join(name);
        let have = dest.exists();
        if have && !(inner.is_empty() && older_than(&dest, YTDLP_AGE)) {
            continue;
        }
        if inner.is_empty() {
            match drift_core::fetch::get_file(url, &dest) {
                Err(_) if have => continue, // offline, or in use: the one we have
                r => r?,
            }
        } else {
            let zip = dir.join(format!("{name}.zip"));
            drift_core::fetch::get_file(url, &zip)?;
            let unpack = dir.join("unpack");
            let _ = std::fs::create_dir_all(&unpack);
            let ok = quiet(Command::new("tar").arg("-xf").arg(&zip).arg("-C").arg(&unpack)).status().map_err(|e| e.to_string())?.success();
            let found = ok.then(|| find(&unpack, inner)).flatten().ok_or(format!("could not unpack {name}"))?;
            std::fs::rename(found, &dest).map_err(|e| e.to_string())?;
            let _ = std::fs::remove_dir_all(&unpack);
            let _ = std::fs::remove_file(&zip);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(0o755));
        }
    }
    Ok(())
}

fn find(dir: &Path, name: &str) -> Option<PathBuf> {
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let p = e.path();
        if p.is_dir() {
            if let Some(f) = find(&p, name) {
                return Some(f);
            }
        } else if p.file_name().is_some_and(|n| n == name) {
            return Some(p);
        }
    }
    None
}

/// yt-dlp with WebPad's tools: Deno for YouTube, ffmpeg from the tools folder or Homebrew.
fn ytdlp(tools: &Path) -> Command {
    let exe = tools.join(TOOLS[0].0);
    let mut c = Command::new(exe);
    quiet(&mut c);
    let deno = tools.join(if cfg!(windows) { "deno.exe" } else { "deno" });
    if deno.exists() {
        c.arg("--js-runtimes").arg(format!("deno:{}", deno.display()));
    }
    if let Some(f) = ffmpeg(tools) {
        c.arg("--ffmpeg-location").arg(f);
    }
    c.args(["--no-playlist", "--no-warnings", "--no-colors"]);
    c
}

fn ffmpeg(tools: &Path) -> Option<PathBuf> {
    [tools.join("ffmpeg.exe"), PathBuf::from("/opt/homebrew/bin/ffmpeg"), PathBuf::from("/usr/local/bin/ffmpeg")].into_iter().find(|p| p.exists())
}

/// yt-dlp's format choice: the best up to `height` lines (0 = best there is). Without ffmpeg,
/// only files that already hold both video and sound.
pub fn format(height: u32, merge: bool) -> String {
    let h = if height > 0 { format!("[height<={height}]") } else { String::new() };
    if merge { format!("bv*{h}+ba/b{h}/b") } else { format!("b{h}/b") }
}

/// From `yt-dlp -J`: the title and the distinct video heights, largest first.
pub fn heights(json: &str) -> Option<(String, Vec<u32>)> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let mut hs: Vec<u32> = v["formats"].as_array()?.iter().filter(|f| f["vcodec"].as_str() != Some("none")).filter_map(|f| f["height"].as_u64()).map(|h| h as u32).filter(|&h| h >= 144).collect();
    hs.sort_unstable_by(|a, b| b.cmp(a));
    hs.dedup();
    Some((v["title"].as_str().unwrap_or("Video").to_string(), hs))
}

/// A yt-dlp progress line (our template): downloaded, total, estimate, speed.
pub fn progress_line(line: &str) -> Option<(u64, u64, f64)> {
    let mut it = line.strip_prefix("WP ")?.split(' ');
    let num = |s: Option<&str>| s.and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
    let (got, total, est, speed) = (num(it.next()), num(it.next()), num(it.next()), num(it.next()));
    Some((got as u64, if total > 0.0 { total } else { est } as u64, speed))
}

impl Videos {
    pub fn new(tools: PathBuf, proxy: EventLoopProxy<UserEvent>) -> Self {
        // Left by a run that ended mid-video (its rows aren't kept). A day old: its yt-dlp may still be finishing.
        for e in std::fs::read_dir(tools.join("parts")).into_iter().flatten().flatten() {
            if older_than(&e.path(), Duration::from_secs(24 * 3600)) {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
        Videos { jobs: Vec::new(), tools, proxy, next: 0 }
    }

    pub fn owns(id: DownloadId) -> bool {
        id.as_u64_pair().0 == TAG
    }

    /// Looks up the video on `url` and answers with UserEvent::VideoFormats (JSON for chrome.html).
    pub fn find(&self, url: String) {
        let (tools, proxy) = (self.tools.clone(), self.proxy.clone());
        std::thread::spawn(move || {
            let r = ensure_tools(&tools).map_err(|e| format!("Couldn't get the video tools: {e}")).and_then(|_| {
                let out = ytdlp(&tools).arg("-J").arg(&url).stdin(Stdio::null()).output().map_err(|e| e.to_string())?;
                if !out.status.success() {
                    let err = String::from_utf8_lossy(&out.stderr);
                    return Err(err.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("No video found on this page.").trim_start_matches("ERROR: ").to_string());
                }
                heights(&String::from_utf8_lossy(&out.stdout)).ok_or("No video found on this page.".to_string())
            });
            let json = match r {
                Ok((title, hs)) => serde_json::json!({ "url": url, "title": title, "heights": hs }),
                Err(e) => serde_json::json!({ "url": url, "error": e }),
            };
            let _ = proxy.send_event(UserEvent::VideoFormats(json.to_string()));
        });
    }

    pub fn start(&mut self, url: &str, height: u32, dir: PathBuf) {
        self.next += 1;
        let job = Job {
            id: uuid::Uuid::from_u64_pair(TAG, self.next),
            url: url.to_string(),
            height,
            dir,
            p: Arc::new(Mutex::new(Progress { name: "Video".into(), status: "running", ..Default::default() })),
            child: Default::default(),
            stop: Default::default(),
            cancelled: Default::default(),
            parts: self.tools.join("parts").join(uuid::Uuid::new_v4().to_string()),
        };
        self.run(&job);
        self.jobs.insert(0, job);
    }

    fn run(&self, j: &Job) {
        let (tools, url, height, dir, parts) = (self.tools.clone(), j.url.clone(), j.height, j.dir.clone(), j.parts.clone());
        let (p, slot, stop, cancelled, proxy) = (j.p.clone(), j.child.clone(), j.stop.clone(), j.cancelled.clone(), self.proxy.clone());
        std::thread::spawn(move || {
            if let Err(e) = ensure_tools(&tools) {
                return fail(&p, format!("couldn't get the video tools: {e}"), &proxy);
            }
            let mut c = ytdlp(&tools);
            let merge = ffmpeg(&tools).is_some();
            c.arg("-f").arg(format(height, merge));
            if merge {
                c.args(["--merge-output-format", "mp4"]);
            }
            let mut temp = std::ffi::OsString::from("temp:");
            temp.push(&parts);
            c.arg("-P").arg(&dir).arg("-P").arg(temp).args(["-o", "%(title).150B.%(ext)s", "--newline", "--progress"])
                .args(["--progress-template", "download:WP %(progress.downloaded_bytes)s %(progress.total_bytes)s %(progress.total_bytes_estimate)s %(progress.speed)s"])
                .args(["--print", "before_dl:TITLE %(title)s", "--print", "after_move:FILE %(filepath)s"])
                .arg(&url)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            #[cfg(unix)]
            std::os::unix::process::CommandExt::process_group(&mut c, 0); // for `kill_tree`
            let mut child = match c.spawn() {
                Ok(ch) => ch,
                Err(e) => return fail(&p, e.to_string(), &proxy),
            };
            let (out, err) = (child.stdout.take(), child.stderr.take());
            {
                let mut slot = slot.lock().unwrap();
                if stop.load(Ordering::Relaxed) {
                    kill_tree(&mut child); // paused or cancelled while it was starting
                }
                *slot = Some(child);
            }
            let errs = std::thread::spawn(move || err.and_then(|e| BufReader::new(e).lines().map_while(Result::ok).filter(|l| l.starts_with("ERROR")).last()));
            for line in out.map(|o| BufReader::new(o).lines().map_while(Result::ok)).into_iter().flatten() {
                let mut g = p.lock().unwrap();
                if let Some((got, total, speed)) = progress_line(&line) {
                    (g.received, g.total, g.speed) = (got, total, speed);
                } else if let Some(t) = line.strip_prefix("TITLE ") {
                    g.name = t.to_string();
                } else if let Some(f) = line.strip_prefix("FILE ") {
                    g.path = Some(PathBuf::from(f));
                }
            }
            // Its output has ended, so everything it started has too.
            let ok = slot.lock().unwrap().take().and_then(|mut ch| ch.wait().ok()).is_some_and(|s| s.success());
            let last = errs.join().ok().flatten();
            if ok || cancelled.load(Ordering::Relaxed) {
                let _ = std::fs::remove_dir_all(&parts);
            }
            let mut g = p.lock().unwrap();
            g.speed = 0.0;
            if ok {
                g.status = "done";
                g.received = g.total.max(g.received);
            } else if stop.load(Ordering::Relaxed) {
                g.status = "paused";
            } else {
                g.status = "failed";
                g.error = Some(last.unwrap_or_else(|| "yt-dlp stopped".into()).trim_start_matches("ERROR: ").to_string());
            }
            drop(g);
            let _ = proxy.send_event(UserEvent::VideoEnded);
        });
    }

    fn job(&self, id: DownloadId) -> Option<&Job> {
        self.jobs.iter().find(|j| j.id == id)
    }

    pub fn pause(&self, id: DownloadId) {
        if let Some(j) = self.job(id) {
            j.stop.store(true, Ordering::Relaxed);
            if let Some(ch) = j.child.lock().unwrap().as_mut() {
                kill_tree(ch);
            }
        }
    }

    /// yt-dlp carries on from its .part files.
    pub fn resume(&self, id: DownloadId) {
        if let Some(j) = self.job(id).filter(|j| matches!(j.p.lock().unwrap().status, "paused" | "failed")) {
            j.stop.store(false, Ordering::Relaxed);
            {
                let mut g = j.p.lock().unwrap();
                (g.status, g.error) = ("running", None);
            }
            self.run(j);
        }
    }

    pub fn remove(&mut self, id: DownloadId) {
        if let Some(j) = self.job(id) {
            j.cancelled.store(true, Ordering::Relaxed);
            if j.p.lock().unwrap().status != "running" {
                let _ = std::fs::remove_dir_all(&j.parts); // else its thread does, once yt-dlp has ended
            }
        }
        self.pause(id);
        self.jobs.retain(|j| j.id != id);
    }

    pub fn path(&self, id: DownloadId) -> Option<PathBuf> {
        self.job(id).and_then(|j| j.p.lock().unwrap().path.clone().or_else(|| Some(j.dir.clone())))
    }

    pub fn active(&self) -> usize {
        self.jobs.iter().filter(|j| j.p.lock().unwrap().status == "running").count()
    }

    pub fn rows(&self) -> Vec<serde_json::Value> {
        self.jobs
            .iter()
            .map(|j| {
                let g = j.p.lock().unwrap();
                serde_json::json!({ "id": j.id, "name": g.name, "received": g.received, "total": g.total, "status": g.status, "error": g.error, "speed": g.speed.round(), "conns": 1, "video": true })
            })
            .collect()
    }
}

fn fail(p: &Mutex<Progress>, e: String, proxy: &EventLoopProxy<UserEvent>) {
    let mut g = p.lock().unwrap();
    (g.status, g.error) = ("failed", Some(e));
    let _ = proxy.send_event(UserEvent::VideoEnded);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_formats_and_reads_progress() {
        assert_eq!(format(720, true), "bv*[height<=720]+ba/b[height<=720]/b");
        assert_eq!(format(0, false), "b/b");
        let j = r#"{"title":"Big Buck Bunny","formats":[{"vcodec":"none","height":null},{"vcodec":"avc1","height":360},{"vcodec":"vp9","height":1080},{"vcodec":"avc1","height":1080},{"vcodec":"x","height":90}]}"#;
        assert_eq!(heights(j), Some(("Big Buck Bunny".into(), vec![1080, 360])));
        assert_eq!(progress_line("WP 1000 NA 5000 250.5"), Some((1000, 5000, 250.5)));
        assert_eq!(progress_line("WP 10 20 NA NA"), Some((10, 20, 0.0)));
        assert_eq!(progress_line("[download] 5%"), None);
    }
}
