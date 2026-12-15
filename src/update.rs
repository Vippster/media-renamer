// In-app updates from this project's GitHub releases, the same way LyrixMatch does it: ask GitHub for the
// newest release; when it's newer than this copy, download only this platform's build, only over https from
// this repository's release downloads, keep it only if it matches the SHA-256 GitHub publishes for it, then
// put it in place of the running program (Windows, Linux) or open it (Mac).
// A copy installed by Setup in Program Files can't replace itself without admin rights, so it downloads the
// release's Setup instead (checked the same way) and hands over to it: Windows asks for admin once, Setup
// replaces the program and starts Media Renamer again.
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub const REPO: &str = "Vippster/media-renamer";

/// This platform's file on every release (the names the release workflow uses).
#[cfg(windows)]
pub const ASSET: &str = "MediaRenamer2.exe";
#[cfg(target_os = "macos")]
pub const ASSET: &str = "MediaRenamer2-mac.dmg";
#[cfg(all(unix, not(target_os = "macos")))]
pub const ASSET: &str = "MediaRenamer2-linux-x86_64.tar.gz";

/// The Windows installer on every release, used to update a copy that Setup installed.
pub const INSTALLER: &str = "MediaRenamer2-Setup.exe";

/// Setup's uninstaller sits beside a copy it installed.
const UNINSTALLER: &str = "unins000.exe";

/// What a new build is called beside the running program until it replaces it.
const STAGED: &str = ".MediaRenamer2-update.new";

/// The running version, from Cargo.toml. A development build can pretend to be older
/// (MR_PRETEND_VERSION=1.9.9) so the newest release looks new; release builds ignore that.
pub fn current() -> String {
    #[cfg(debug_assertions)]
    if let Some(v) = std::env::var("MR_PRETEND_VERSION").ok().filter(|v| parse(v).is_some()) {
        return v.trim().trim_start_matches('v').to_string();
    }
    env!("CARGO_PKG_VERSION").to_string()
}

/// "2.1.0" or "v2.1.0" → (2, 1, 0). Anything else (2.1, 2.1.0-beta, 2026.12.13) → None.
pub fn parse(v: &str) -> Option<(u64, u64, u64)> {
    let v = v.trim();
    let v = v.strip_prefix('v').unwrap_or(v);
    let mut parts = v.split('.').map(|p| (!p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())).then(|| p.parse::<u64>().ok()).flatten());
    let r = (parts.next()??, parts.next()??, parts.next()??);
    parts.next().is_none().then_some(r)
}

/// Is version `a` newer than version `b`? False when either isn't X.Y.Z.
pub fn is_newer(a: &str, b: &str) -> bool {
    matches!((parse(a), parse(b)), (Some(x), Some(y)) if x > y)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
    /// Lower-case hex.
    pub sha256: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    /// The release notes as GitHub has them (Markdown), cut to about 4,000 characters.
    pub notes: String,
    pub page: String,
    pub asset: Asset,
    /// The Windows installer, when the release has one (from 2.2.0).
    pub installer: Option<Asset>,
}

// One of these exists per update check, so its size doesn't matter.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq)]
pub enum Check {
    UpToDate { latest: String },
    Available(Release),
}

/// Reads GitHub's answer about the latest release. A release is only offered with a build whose address is
/// exactly this repository's download for that tag, whose size is known and that has a SHA-256 digest.
pub fn evaluate(rel: &Value, current: &str, asset_name: &str) -> Result<Check, String> {
    let tag = rel["tag_name"].as_str().unwrap_or_default();
    if parse(tag).is_none() {
        return Err(format!("the newest release has an unexpected tag ({tag:?})"));
    }
    let latest = tag.trim_start_matches('v').to_string();
    let not_final = rel["draft"].as_bool() == Some(true) || rel["prerelease"].as_bool() == Some(true);
    if not_final || !is_newer(tag, current) {
        return Ok(Check::UpToDate { latest });
    }
    let asset = asset_of(rel, tag, asset_name).ok_or_else(|| format!("Media Renamer {latest} is out, but its release has no usable {asset_name}"))?;
    let installer = if cfg!(windows) { asset_of(rel, tag, INSTALLER) } else { None };
    let page = rel["html_url"]
        .as_str()
        .filter(|u| u.starts_with(&format!("https://github.com/{REPO}/")))
        .map_or_else(|| format!("https://github.com/{REPO}/releases/tag/{tag}"), String::from);
    let notes: String = rel["body"].as_str().unwrap_or_default().chars().take(4000).collect();
    Ok(Check::Available(Release { version: latest, notes, page, asset, installer }))
}

/// One file of the release, if it's exactly this repository's download for that tag with a known size and SHA-256.
fn asset_of(rel: &Value, tag: &str, name: &str) -> Option<Asset> {
    let a = rel["assets"].as_array()?.iter().find(|a| a["name"].as_str() == Some(name))?;
    let url = format!("https://github.com/{REPO}/releases/download/{tag}/{name}");
    let sha256 = a["digest"]
        .as_str()
        .and_then(|d| d.strip_prefix("sha256:"))
        .filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
        .map(str::to_ascii_lowercase)?;
    let size = a["size"].as_u64().filter(|&s| s > 0)?;
    (a["browser_download_url"].as_str() == Some(url.as_str())).then(|| Asset { name: name.into(), url, size, sha256 })
}

fn net_error(e: ureq::Error) -> String {
    match e {
        ureq::Error::Timeout(_) => "GitHub didn't answer in time".into(),
        ureq::Error::StatusCode(c) => format!("GitHub answered {c}"),
        _ => "no connection to GitHub".into(),
    }
}

/// Asks GitHub for the newest release (one small request, at most 10 seconds).
pub fn check() -> Result<Check, String> {
    let agent: ureq::Agent = crate::net::builder(Some(Duration::from_secs(10)), None).https_only(true).http_status_as_error(false).build().into();
    let mut resp = agent.get(&format!("https://api.github.com/repos/{REPO}/releases/latest")).header("Accept", "application/vnd.github+json").call().map_err(net_error)?;
    match resp.status().as_u16() {
        200 => {}
        404 => return Err("there's no release on GitHub yet".into()),
        403 | 429 => return Err("GitHub is limiting checks from this connection; try again in an hour".into()),
        s => return Err(format!("GitHub answered {s}")),
    }
    let text = resp.body_mut().read_to_string().map_err(net_error)?;
    let v: Value = serde_json::from_str(&text).map_err(|_| "GitHub's answer couldn't be read".to_string())?;
    evaluate(&v, &current(), ASSET)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn part_of(dest: &Path) -> PathBuf {
    let mut s = dest.as_os_str().to_owned();
    s.push(".part");
    PathBuf::from(s)
}

/// Downloads `a` to `dest`, reporting (bytes so far, size). The file is only kept when its size and SHA-256
/// match what GitHub published; otherwise nothing is left behind and the reason comes back.
pub fn download(a: &Asset, dest: &Path, progress: &mut dyn FnMut(u64, u64), cancel: &AtomicBool) -> Result<(), String> {
    // No limit on the whole download (a slow line is fine), but 30 seconds without any data is not.
    let agent: ureq::Agent = crate::net::builder(None, Some(Duration::from_secs(30))).https_only(true).build().into();
    download_via(&agent, a, dest, progress, cancel)
}

fn download_via(agent: &ureq::Agent, a: &Asset, dest: &Path, progress: &mut dyn FnMut(u64, u64), cancel: &AtomicBool) -> Result<(), String> {
    let part = part_of(dest);
    let _ = std::fs::remove_file(&part);
    let res = (|| {
        let mut resp = agent.get(&a.url).call().map_err(|e| format!("The download failed: {}", net_error(e)))?;
        let mut body = resp.body_mut().with_config().limit(a.size + 1).reader();
        let mut file = std::fs::File::create(&part).map_err(|e| format!("Couldn't save the download in {}: {e}", part.parent().unwrap_or(Path::new("")).display()))?;
        let mut hash = Sha256::new();
        let (mut got, mut buf, mut shown) = (0u64, vec![0u8; 256 << 10], Instant::now());
        progress(0, a.size);
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err("Cancelled.".to_string());
            }
            let n = match body.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(format!("The download stopped: {e}")),
            };
            got += n as u64;
            if got > a.size {
                return Err("The download is bigger than GitHub said it would be, so it was thrown away.".to_string());
            }
            file.write_all(&buf[..n]).map_err(|e| format!("Couldn't save the download: {e}"))?;
            hash.update(&buf[..n]);
            if shown.elapsed() >= Duration::from_millis(150) {
                progress(got, a.size);
                shown = Instant::now();
            }
        }
        file.sync_all().map_err(|e| format!("Couldn't save the download: {e}"))?;
        drop(file);
        progress(got, a.size);
        if got != a.size {
            return Err(format!("The download was incomplete ({got} of {} bytes). Try again.", a.size));
        }
        if hex(&hash.finalize()) != a.sha256 {
            return Err("The download didn't match GitHub's checksum, so it was thrown away. Try again.".to_string());
        }
        std::fs::rename(&part, dest).map_err(|e| format!("Couldn't save the download: {e}"))
    })();
    if res.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    res
}

/// What happened after a successful download.
#[derive(Debug, PartialEq)]
pub enum Installed {
    /// The new version is in place of this one: start it and close.
    Restart(PathBuf),
    /// The new version was saved (and on a Mac, opened); the text says what to do with it.
    Saved(PathBuf, String),
    /// Setup is running and takes it from here: close so it can replace the program.
    Handoff,
}

/// The running program, as the path it was started from (people rename it, e.g. "Media Renamer 2.0.exe").
fn running_exe() -> Result<PathBuf, String> {
    std::env::current_exe().map_err(|e| format!("Couldn't find the running program: {e}"))
}

/// The Downloads folder, for a build that can't replace this one by itself.
fn downloads() -> PathBuf {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
    home.map(|h| h.join("Downloads")).filter(|d| d.is_dir()).unwrap_or_else(std::env::temp_dir)
}

/// Can a new file be made beside the program? (Not in Program Files without admin, for example.)
fn can_write(dir: &Path) -> bool {
    let probe = dir.join(".MediaRenamer2-write-test");
    let ok = std::fs::OpenOptions::new().write(true).create_new(true).open(&probe).is_ok();
    let _ = std::fs::remove_file(&probe);
    ok
}

/// `MediaRenamer2.exe` → `MediaRenamer2.exe.old`: where the running program goes while the new one takes its name.
pub fn old_path(exe: &Path) -> PathBuf {
    let mut s = exe.as_os_str().to_owned();
    s.push(".old");
    PathBuf::from(s)
}

/// Puts `new` in place of the running program `exe`. Windows can't overwrite a running program but can rename
/// it, so it moves aside as .old (deleted at the next start); if the new one can't take its place, the old
/// one is put back.
pub fn swap_with_backup(exe: &Path, new: &Path) -> Result<(), String> {
    let old = old_path(exe);
    let _ = std::fs::remove_file(&old);
    std::fs::rename(exe, &old).map_err(|e| format!("Couldn't move the running program aside: {e}"))?;
    if let Err(e) = std::fs::rename(new, exe) {
        let _ = std::fs::rename(&old, exe);
        return Err(format!("Couldn't put the new version in place, so this version stays: {e}"));
    }
    Ok(())
}

/// After an update: remove the old program and any half-finished download beside this one. The old program
/// may still be closing, so this tries for a few seconds (on a background thread).
pub fn clean_up_later() {
    let Ok(exe) = std::env::current_exe() else { return };
    std::thread::spawn(move || {
        let dir = exe.parent().map(Path::to_path_buf).unwrap_or_default();
        let staged = dir.join(STAGED);
        let leftovers = [old_path(&exe), part_of(&staged), staged];
        for _ in 0..20 {
            let mut left = false;
            for f in &leftovers {
                if f.exists() && std::fs::remove_file(f).is_err() {
                    left = true;
                }
            }
            if !left {
                return;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    });
}

/// Takes the program out of a release's .tar.gz.
#[cfg(any(target_os = "linux", test))]
fn unpack_program(tgz: &Path, name: &str, dest: &Path) -> Result<(), String> {
    let file = std::fs::File::open(tgz).map_err(|e| e.to_string())?;
    let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(file));
    for entry in archive.entries().map_err(|e| format!("The download couldn't be unpacked: {e}"))? {
        let mut entry = entry.map_err(|e| format!("The download couldn't be unpacked: {e}"))?;
        let path = entry.path().map_err(|e| e.to_string())?.into_owned();
        if entry.header().entry_type().is_file() && path.file_name().is_some_and(|n| n == name) {
            let mut out = std::fs::File::create(dest).map_err(|e| format!("Couldn't save the new version: {e}"))?;
            std::io::copy(&mut entry, &mut out).map_err(|e| format!("Couldn't save the new version: {e}"))?;
            out.sync_all().map_err(|e| e.to_string())?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(dest, std::fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
            }
            return Ok(());
        }
    }
    Err(format!("The download has no {name} in it."))
}

/// How the app starts Setup for an update: progress only, no questions (the settings are kept as they are),
/// and Setup waits for this copy to close, then starts the new one.
pub fn setup_args(from: &str) -> Vec<String> {
    ["/SILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/UPDATE"].iter().map(|s| s.to_string()).chain([format!("/FROM={from}")]).collect()
}

/// Downloads and checks `r`'s build, then puts it in place where this platform allows.
pub fn install(r: &Release, progress: &mut dyn FnMut(u64, u64), cancel: &AtomicBool) -> Result<Installed, String> {
    install_for(&running_exe()?, r, progress, cancel)
}

/// `install` for a given program path (the tests use a stand-in).
pub fn install_for(exe: &Path, r: &Release, progress: &mut dyn FnMut(u64, u64), cancel: &AtomicBool) -> Result<Installed, String> {
    let dir = exe.parent().ok_or("The running program has no folder")?.to_path_buf();
    let a = &r.asset;
    // Mac: the .app bundle is replaced by hand from the opened disk image.
    if cfg!(target_os = "macos") {
        let dmg = downloads().join(format!("MediaRenamer2-{}-mac.dmg", r.version));
        download(a, &dmg, progress, cancel)?;
        let _ = std::process::Command::new("open").arg(&dmg).spawn();
        return Ok(Installed::Saved(
            dmg.clone(),
            format!(
                "Media Renamer {} is downloaded and opened ({}). Quit Media Renamer, drag it into Applications and choose Replace, then open it again.",
                r.version,
                dmg.display()
            ),
        ));
    }
    // Installed by Setup in Program Files: let the new version's Setup do it (it asks for admin once).
    #[cfg(windows)]
    if let Some(i) = r.installer.as_ref().filter(|_| dir.join(UNINSTALLER).is_file() && !can_write(&dir)) {
        let setup = std::env::temp_dir().join(format!("MediaRenamer2-Setup-{}.exe", r.version));
        download(i, &setup, progress, cancel)?;
        std::process::Command::new(&setup)
            .args(setup_args(&current()))
            .spawn()
            .map_err(|e| format!("Couldn't start Setup ({}): {e}", setup.display()))?;
        return Ok(Installed::Handoff);
    }
    if !can_write(&dir) {
        let keep = downloads().join(format!("MediaRenamer2-{}{}", r.version, if cfg!(windows) { ".exe" } else { "-linux-x86_64.tar.gz" }));
        download(a, &keep, progress, cancel)?;
        return Ok(Installed::Saved(
            keep.clone(),
            format!(
                "Media Renamer can't replace itself in {} (no permission to write there). Version {} is saved as {}: close Media Renamer and put it in place of the old one.",
                dir.display(),
                r.version,
                keep.display()
            ),
        ));
    }
    let staged = dir.join(STAGED);
    let _ = std::fs::remove_file(&staged);
    #[cfg(target_os = "linux")]
    {
        let tgz = std::env::temp_dir().join(format!("MediaRenamer2-{}-linux.tar.gz", r.version));
        download(a, &tgz, progress, cancel)?;
        let unpacked = unpack_program(&tgz, "MediaRenamer2", &staged);
        let _ = std::fs::remove_file(&tgz);
        unpacked?;
        // Linux can replace a running program's file directly.
        std::fs::rename(&staged, exe).map_err(|e| {
            let _ = std::fs::remove_file(&staged);
            format!("Couldn't put the new version in place, so this version stays: {e}")
        })?;
        return Ok(Installed::Restart(exe.to_path_buf()));
    }
    #[cfg(not(target_os = "linux"))]
    {
        download(a, &staged, progress, cancel)?;
        if let Err(e) = swap_with_backup(exe, &staged) {
            let _ = std::fs::remove_file(&staged);
            return Err(e);
        }
        Ok(Installed::Restart(exe.to_path_buf()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mr2-upd-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn versions() {
        assert_eq!(parse("2.1.0"), Some((2, 1, 0)));
        assert_eq!(parse("v2.10.3"), Some((2, 10, 3)));
        assert_eq!(parse(" 2.1.0 "), Some((2, 1, 0)));
        for bad in ["", "2.1", "2.1.0.1", "2.1.0-beta", "v", "2026.12.13.1026", "2..1", "x.y.z", "+2.1.0"] {
            assert_eq!(parse(bad), None, "{bad}");
        }
        assert!(is_newer("2.10.0", "2.9.9"));
        assert!(is_newer("v3.0.0", "2.99.99"));
        assert!(is_newer("2.1.1", "2.1.0"));
        assert!(!is_newer("2.1.0", "2.1.0"));
        assert!(!is_newer("2.0.9", "2.1.0"));
        assert!(!is_newer("nonsense", "2.1.0"));
        assert!(!is_newer("2.2.0", "nonsense"));
        assert_eq!(current(), env!("CARGO_PKG_VERSION").to_string(), "tests run without MR_PRETEND_VERSION");
    }

    fn release(tag: &str, asset: Value) -> Value {
        json!({ "tag_name": tag, "draft": false, "prerelease": false, "body": "Fixes things.",
                "html_url": format!("https://github.com/{REPO}/releases/tag/{tag}"), "assets": [asset] })
    }

    fn good_asset(tag: &str) -> Value {
        json!({ "name": "MediaRenamer2.exe", "size": 11434496,
                "browser_download_url": format!("https://github.com/{REPO}/releases/download/{tag}/MediaRenamer2.exe"),
                "digest": "sha256:6A2878CDA3458D031B01933FA2B5E3D283FA3CA8689E9996EEF4CA1D8616C12E" })
    }

    #[test]
    fn offers_a_newer_release() {
        let got = evaluate(&release("v2.2.0", good_asset("v2.2.0")), "2.1.0", "MediaRenamer2.exe").unwrap();
        let Check::Available(r) = got else { panic!("{got:?}") };
        assert_eq!(r.version, "2.2.0");
        assert_eq!(r.asset.size, 11434496);
        assert_eq!(r.asset.sha256, "6a2878cda3458d031b01933fa2b5e3d283fa3ca8689e9996eef4ca1d8616c12e");
        assert_eq!(r.asset.url, "https://github.com/Vippster/media-renamer/releases/download/v2.2.0/MediaRenamer2.exe");
        assert_eq!(r.notes, "Fixes things.");
    }

    #[cfg(windows)]
    #[test]
    fn picks_up_the_installer_when_the_release_has_one() {
        let setup = |tag: &str| {
            json!({ "name": INSTALLER, "size": 6393449,
                    "browser_download_url": format!("https://github.com/{REPO}/releases/download/{tag}/{INSTALLER}"),
                    "digest": "sha256:8d5962629c952e86980a6932b0f63f5a99ce62c06bb75e48760747f7c215b19d" })
        };
        let with = |installer: Value| {
            let mut v = release("v2.3.0", good_asset("v2.3.0"));
            v["assets"].as_array_mut().unwrap().push(installer);
            match evaluate(&v, "2.2.0", ASSET).unwrap() {
                Check::Available(r) => r.installer,
                other => panic!("{other:?}"),
            }
        };
        let i = with(setup("v2.3.0")).expect("installer");
        assert_eq!(i.url, "https://github.com/Vippster/media-renamer/releases/download/v2.3.0/MediaRenamer2-Setup.exe");
        assert_eq!(i.size, 6393449);
        // A release without one (2.1.0 and older), or with an unsafe one, still offers the program itself.
        let Check::Available(r) = evaluate(&release("v2.3.0", good_asset("v2.3.0")), "2.2.0", ASSET).unwrap() else { panic!() };
        assert_eq!(r.installer, None);
        let mut elsewhere = setup("v2.3.0");
        elsewhere["browser_download_url"] = json!("https://evil.example/MediaRenamer2-Setup.exe");
        assert_eq!(with(elsewhere), None);
        let mut no_digest = setup("v2.3.0");
        no_digest["digest"] = Value::Null;
        assert_eq!(with(no_digest), None);
    }

    #[test]
    fn setup_is_started_quietly_and_told_where_it_came_from() {
        assert_eq!(setup_args("2.2.0"), ["/SILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/UPDATE", "/FROM=2.2.0"]);
    }

    #[test]
    fn same_older_draft_or_prerelease_is_up_to_date() {
        let up = |v: Value, cur: &str| evaluate(&v, cur, "MediaRenamer2.exe").unwrap();
        assert_eq!(up(release("v2.1.0", good_asset("v2.1.0")), "2.1.0"), Check::UpToDate { latest: "2.1.0".into() });
        assert_eq!(up(release("v2.0.0", good_asset("v2.0.0")), "2.1.0"), Check::UpToDate { latest: "2.0.0".into() });
        let mut draft = release("v2.2.0", good_asset("v2.2.0"));
        draft["draft"] = json!(true);
        assert!(matches!(up(draft, "2.1.0"), Check::UpToDate { .. }));
        let mut pre = release("v2.2.0", good_asset("v2.2.0"));
        pre["prerelease"] = json!(true);
        assert!(matches!(up(pre, "2.1.0"), Check::UpToDate { .. }));
    }

    #[test]
    fn refuses_unsafe_or_incomplete_builds() {
        let bad = |change: &dyn Fn(&mut Value)| {
            let mut a = good_asset("v2.2.0");
            change(&mut a);
            evaluate(&release("v2.2.0", a), "2.1.0", "MediaRenamer2.exe")
        };
        assert!(bad(&|a| a["browser_download_url"] = json!("https://evil.example/MediaRenamer2.exe")).is_err());
        assert!(bad(&|a| a["browser_download_url"] = json!("http://github.com/Vippster/media-renamer/releases/download/v2.2.0/MediaRenamer2.exe")).is_err());
        assert!(bad(&|a| a["browser_download_url"] = json!("https://github.com/someone/else/releases/download/v2.2.0/MediaRenamer2.exe")).is_err());
        assert!(bad(&|a| a["digest"] = Value::Null).is_err());
        assert!(bad(&|a| a["digest"] = json!("sha1:abc")).is_err());
        assert!(bad(&|a| a["digest"] = json!("sha256:1234")).is_err());
        assert!(bad(&|a| a["size"] = json!(0)).is_err());
        assert!(bad(&|a| a["name"] = json!("MediaRenamer2-mac.dmg")).is_err(), "no build for this platform");
        assert!(evaluate(&release("latest", good_asset("latest")), "2.1.0", "MediaRenamer2.exe").is_err(), "odd tag");
    }

    #[test]
    fn page_link_stays_on_this_repository() {
        let mut v = release("v2.2.0", good_asset("v2.2.0"));
        v["html_url"] = json!("https://evil.example/");
        let Check::Available(r) = evaluate(&v, "2.1.0", "MediaRenamer2.exe").unwrap() else { panic!() };
        assert_eq!(r.page, "https://github.com/Vippster/media-renamer/releases/tag/v2.2.0");
    }

    #[test]
    fn swap_puts_the_new_program_in_place_and_keeps_the_old_one_aside() {
        let d = tmp("swap");
        let (exe, new) = (d.join("Media Renamer 2.0.exe"), d.join(STAGED));
        std::fs::write(&exe, b"old").unwrap();
        std::fs::write(&new, b"new").unwrap();
        swap_with_backup(&exe, &new).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"new");
        assert_eq!(std::fs::read(old_path(&exe)).unwrap(), b"old");
        assert!(!new.exists());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn failed_swap_puts_the_old_program_back() {
        let d = tmp("rollback");
        let exe = d.join("MediaRenamer2.exe");
        std::fs::write(&exe, b"old").unwrap();
        // The new file is missing, so it can't take the program's place.
        assert!(swap_with_backup(&exe, &d.join("missing")).is_err());
        assert_eq!(std::fs::read(&exe).unwrap(), b"old");
        assert!(!old_path(&exe).exists());
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// There's no https server in tests, so these run on plain http with an agent that allows it; the app's own
    /// agent refuses http (download_is_refused_over_plain_http).
    fn serve(body: Vec<u8>) -> String {
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for s in listener.incoming().take(1) {
                let mut s = s.unwrap();
                let mut buf = [0u8; 2048];
                let _ = s.read(&mut buf);
                let _ = s.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).as_bytes());
                let _ = s.write_all(&body);
            }
        });
        format!("http://{addr}/MediaRenamer2.exe")
    }

    fn asset_for(url: String, body: &[u8]) -> Asset {
        Asset { name: "MediaRenamer2.exe".into(), url, size: body.len() as u64, sha256: hex(&Sha256::digest(body)) }
    }

    #[test]
    fn download_is_refused_over_plain_http() {
        let d = tmp("http");
        let body = b"program".to_vec();
        let a = asset_for(serve(body.clone()), &body);
        let dest = d.join("MediaRenamer2.exe");
        assert!(download(&a, &dest, &mut |_, _| {}, &AtomicBool::new(false)).is_err());
        assert!(!dest.exists() && !part_of(&dest).exists());
        std::fs::remove_dir_all(&d).unwrap();
    }

    fn plain() -> ureq::Agent {
        crate::net::agent(Some(Duration::from_secs(10)), None)
    }

    #[test]
    fn download_keeps_a_file_that_matches() {
        let d = tmp("good");
        let body: Vec<u8> = (0..700_000u32).map(|i| (i % 251) as u8).collect();
        let a = asset_for(serve(body.clone()), &body);
        let dest = d.join("new.exe");
        let mut last = (0, 0);
        download_via(&plain(), &a, &dest, &mut |g, t| last = (g, t), &AtomicBool::new(false)).unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), body);
        assert_eq!(last, (body.len() as u64, body.len() as u64));
        assert!(!part_of(&dest).exists());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn download_throws_away_a_wrong_checksum() {
        let d = tmp("sha");
        let body = b"tampered program".to_vec();
        let mut a = asset_for(serve(body.clone()), &body);
        a.sha256 = hex(&Sha256::digest(b"the real program"));
        let dest = d.join("new.exe");
        let err = download_via(&plain(), &a, &dest, &mut |_, _| {}, &AtomicBool::new(false)).unwrap_err();
        assert!(err.contains("checksum"), "{err}");
        assert!(!dest.exists() && !part_of(&dest).exists());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn download_throws_away_a_wrong_size() {
        let d = tmp("size");
        let body = b"program".to_vec();
        let mut a = asset_for(serve(body.clone()), &body);
        a.size = 5; // GitHub said 5 bytes, 7 came
        let dest = d.join("new.exe");
        assert!(download_via(&plain(), &a, &dest, &mut |_, _| {}, &AtomicBool::new(false)).is_err());
        let mut b = asset_for(serve(body.clone()), &body);
        b.size = 9; // GitHub said 9 bytes, 7 came
        assert!(download_via(&plain(), &b, &dest, &mut |_, _| {}, &AtomicBool::new(false)).is_err());
        assert!(!dest.exists() && !part_of(&dest).exists());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn download_can_be_cancelled() {
        let d = tmp("cancel");
        let body = vec![7u8; 100_000];
        let a = asset_for(serve(body.clone()), &body);
        let dest = d.join("new.exe");
        let err = download_via(&plain(), &a, &dest, &mut |_, _| {}, &AtomicBool::new(true)).unwrap_err();
        assert_eq!(err, "Cancelled.");
        assert!(!dest.exists() && !part_of(&dest).exists());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn hex_matches_a_known_sha256() {
        assert_eq!(hex(&Sha256::digest(b"abc")), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn unpacks_the_program_from_the_linux_tarball() {
        let d = tmp("tgz");
        let tgz = d.join("MediaRenamer2-linux-x86_64.tar.gz");
        {
            let gz = flate2::write::GzEncoder::new(std::fs::File::create(&tgz).unwrap(), flate2::Compression::default());
            let mut t = tar::Builder::new(gz);
            let mut h = tar::Header::new_gnu();
            h.set_size(7);
            h.set_mode(0o755);
            h.set_cksum();
            t.append_data(&mut h, "MediaRenamer2", &b"program"[..]).unwrap();
            t.into_inner().unwrap().finish().unwrap();
        }
        let out = d.join("staged");
        unpack_program(&tgz, "MediaRenamer2", &out).unwrap();
        assert_eq!(std::fs::read(&out).unwrap(), b"program");
        assert!(unpack_program(&tgz, "Other", &d.join("x")).is_err());
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// The real thing against GitHub: pretend to be 1.9.9, find the newest release, download its build in
    /// place of a stand-in program and check it. Needs the internet: cargo test -- --ignored real_update
    #[test]
    #[ignore]
    fn real_update_from_github() {
        let agent: ureq::Agent = crate::net::builder(Some(Duration::from_secs(10)), None).build().into();
        let text = agent.get(&format!("https://api.github.com/repos/{REPO}/releases/latest")).call().unwrap().body_mut().read_to_string().unwrap();
        let Check::Available(r) = evaluate(&serde_json::from_str(&text).unwrap(), "1.9.9", ASSET).unwrap() else { panic!("nothing offered") };
        println!("offered {} ({} bytes, sha256 {})", r.version, r.asset.size, r.asset.sha256);
        let d = tmp("real");
        let exe = d.join("MediaRenamer2.exe");
        std::fs::write(&exe, b"stand-in").unwrap();
        let mut last = (0, 0);
        let got = install_for(&exe, &r, &mut |a, b| last = (a, b), &AtomicBool::new(false)).unwrap();
        println!("{got:?}");
        assert_eq!(last, (r.asset.size, r.asset.size));
        if cfg!(windows) {
            assert_eq!(got, Installed::Restart(exe.clone()));
            assert_eq!(hex(&Sha256::digest(std::fs::read(&exe).unwrap())), r.asset.sha256);
            assert_eq!(std::fs::read(old_path(&exe)).unwrap(), b"stand-in");
        }
        std::fs::remove_dir_all(&d).unwrap();
    }
}
