//! Self-update from the public downloads repo: a check at start and every 6 hours, then on the
//! user's click a download and a hand-over to a small script that installs it once WebPad has quit.
use crate::UserEvent;
use drift_core::update;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tao::event_loop::EventLoopProxy;

/// Betas count as updates too (the setting, for the threads here).
pub static BETAS: AtomicBool = AtomicBool::new(false);

/// Looks for a newer release on its own thread; a find comes back as `UserEvent::UpdateFound`.
pub fn watch(dir: PathBuf, proxy: EventLoopProxy<UserEvent>) {
    std::thread::spawn(move || loop {
        if let Ok(Some((ver, url))) = check(&dir) {
            let _ = proxy.send_event(UserEvent::UpdateFound(ver, url));
        }
        std::thread::sleep(Duration::from_secs(6 * 3600));
    });
}

/// The "Check for updates" button: one check now; nothing newer comes back as `UpdateChecked`.
pub fn check_now(dir: PathBuf, proxy: EventLoopProxy<UserEvent>) {
    std::thread::spawn(move || {
        let _ = proxy.send_event(match check(&dir) {
            Ok(Some((ver, url))) => UserEvent::UpdateFound(ver, url),
            Ok(None) => UserEvent::UpdateChecked(None),
            Err(e) => UserEvent::UpdateChecked(Some(e)),
        });
    });
}

/// The newest release, if newer than this WebPad: (version, installer URL).
fn check(dir: &Path) -> Result<Option<(String, String)>, String> {
    let _ = std::fs::create_dir_all(dir);
    let file = dir.join("latest.json");
    drift_core::fetch::get_file(update::LATEST_URL, &file).map_err(|e| e.to_string())?;
    let json = std::fs::read_to_string(&file).map_err(|e| e.to_string())?;
    Ok(update::pick(&json, std::env::consts::OS, std::env::consts::ARCH, env!("CARGO_PKG_VERSION"), BETAS.load(Ordering::Relaxed)))
}

/// Downloads the installer on its own thread, then starts the installing script.
/// `UpdateReady` means WebPad should quit now so the script can replace it.
pub fn install(dir: PathBuf, url: String, proxy: EventLoopProxy<UserEvent>) {
    std::thread::spawn(move || {
        let name = url.rsplit('/').next().unwrap_or("update").to_string();
        let file = dir.join(&name);
        let done = drift_core::fetch::get_file(&url, &file).and_then(|_| hand_over(&file));
        let _ = proxy.send_event(match done {
            Ok(()) => UserEvent::UpdateReady,
            Err(e) => UserEvent::UpdateFailed(e),
        });
    });
}

/// Shell: wait for WebPad (process $1) to end, by force after 5 s.
#[cfg(not(windows))]
const WAIT: &str = "i=0; while kill -0 \"$1\" 2>/dev/null; do i=$((i+1)); [ $i -ge 25 ] && kill -9 \"$1\"; sleep 0.2; done; ";

/// Start WebPad again once this one has quit (tray menu's Restart). The helper waits for this
/// process to end, ends it by force after 5 s if it hangs, and only then starts the new one, so two
/// WebPads never share the same page data (a second one gets blank pages).
pub fn relaunch() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let pid = std::process::id();
    #[cfg(windows)]
    let c = {
        use std::os::windows::process::CommandExt;
        let script = format!(
            "$p = Get-Process -Id {pid} -ErrorAction SilentlyContinue; if ($p -and -not $p.WaitForExit(5000)) {{ Stop-Process -Id {pid} -Force }}; Start-Process -FilePath '{}'",
            exe.display().to_string().replace('\'', "''")
        );
        std::process::Command::new("powershell")
            .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script])
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .spawn()
    };
    #[cfg(not(windows))]
    let c = {
        // macOS: reopen the .app (so it starts as an app, not a bare binary); elsewhere the binary itself.
        let app = exe.ancestors().nth(3).filter(|a| a.extension().is_some_and(|e| e == "app"));
        let start = if app.is_some() { "open \"$2\"" } else { "\"$2\" &" };
        let script = format!("{WAIT}{start}");
        let target = app.map(|a| a.to_path_buf()).unwrap_or_else(|| exe.clone());
        std::process::Command::new("/bin/sh").arg("-c").arg(script).arg("sh").arg(pid.to_string()).arg(target).spawn()
    };
    c.map(|_| ()).map_err(|e| e.to_string())
}

#[cfg(windows)]
fn hand_over(setup: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    // Wait for WebPad to quit, install silently over it, start the new one.
    std::process::Command::new("cmd")
        .raw_arg(format!("/C ping -n 3 127.0.0.1 >nul & \"{}\" /S & start \"\" \"{}\"", setup.display(), exe.display()))
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(target_os = "macos")]
fn hand_over(dmg: &Path) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    // .../WebPad.app/Contents/MacOS/webpad
    let app = exe.ancestors().nth(3).filter(|a| a.extension().is_some_and(|e| e == "app")).ok_or("WebPad isn't running from WebPad.app")?;
    // Copy the new app next to the old one first, so a failed copy leaves the old app in place.
    // Whatever fails, WebPad opens again.
    let script = format!(r#"{WAIT}m=$(mktemp -d); if hdiutil attach -nobrowse -quiet -mountpoint "$m" "$2"; then
rm -rf "$3.new"; if ditto "$m/WebPad.app" "$3.new"; then rm -rf "$3" && mv "$3.new" "$3"; fi
hdiutil detach -quiet "$m"; fi; open "$3""#);
    std::process::Command::new("/bin/sh").arg("-c").arg(script).arg("sh").arg(std::process::id().to_string()).arg(dmg).arg(app).spawn().map(|_| ()).map_err(|e| e.to_string())
}

#[cfg(not(any(windows, target_os = "macos")))]
fn hand_over(_: &Path) -> Result<(), String> {
    Err("updates aren't supported on this system".into())
}
