// Moving and copying files, including to a NAS, and finding the subtitles that belong to a video.
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::sync_channel;
use std::time::{Duration, Instant};

/// Files that follow their video when "move .nfo files and pictures" is on.
const OTHER_SIDECAR_EXT: &[&str] = &["nfo", "jpg", "jpeg", "png", "txt"];

fn ext_lower(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

// ---- copying -------------------------------------------------------------------

/// Bytes done, bytes in all, for the progress line.
pub type Progress<'a> = &'a mut dyn FnMut(u64, u64);

const CHUNK: usize = 8 << 20; // 8 MiB: big writes keep a network share busy.

/// `\\server\share\...` → "server", to spot copies within one NAS.
fn unc_server(p: &Path) -> Option<String> {
    let s = p.to_string_lossy().replace('/', "\\");
    let rest = s.strip_prefix(r"\\?\UNC\").or_else(|| s.strip_prefix(r"\\"))?;
    rest.split('\\').next().filter(|h| !h.is_empty() && *h != "?").map(str::to_lowercase)
}

/// Copy a file. Within one NAS (both paths \\server\...), Windows' own copy lets the NAS copy it
/// itself without the data crossing the network twice. Otherwise one thread reads while another writes,
/// in 8 MiB blocks, so the disk and the network both stay busy; progress is reported as it goes.
pub fn copy_file(from: &Path, to: &Path, progress: Progress) -> std::io::Result<()> {
    let total = std::fs::metadata(from)?.len();
    // Never replace a file that is already there (and never clean one up that we didn't make).
    if to.exists() {
        return Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, format!("{} already exists", to.display())));
    }
    let same_server = unc_server(from).is_some_and(|a| unc_server(to).is_some_and(|b| a == b));
    let result = if same_server {
        std::fs::copy(from, to).map(|_| progress(total, total))
    } else {
        pipe_copy(from, to, total, progress)
    };
    let result = result.and_then(|_| {
        // Don't remove anything unless the whole file arrived.
        let got = std::fs::metadata(to)?.len();
        if got == total { Ok(()) } else { Err(std::io::Error::other(format!("copy is incomplete ({got} of {total} bytes)"))) }
    });
    if result.as_ref().is_err_and(|e| e.kind() != std::io::ErrorKind::AlreadyExists) {
        let _ = std::fs::remove_file(to);
    }
    result
}

fn pipe_copy(from: &Path, to: &Path, total: u64, progress: Progress) -> std::io::Result<()> {
    let mut src = std::fs::File::open(from)?;
    let modified = src.metadata().and_then(|m| m.modified()).ok();
    let mut dst = std::fs::OpenOptions::new().write(true).create_new(true).open(to)?;
    // Reserving the size up front helps the NAS lay the file out in one piece.
    let _ = dst.set_len(total);
    let (tx, rx) = sync_channel::<std::io::Result<Vec<u8>>>(4);
    let reader = std::thread::spawn(move || {
        loop {
            let mut buf = vec![0u8; CHUNK];
            let mut filled = 0;
            while filled < CHUNK {
                match src.read(&mut buf[filled..]) {
                    Ok(0) => break,
                    Ok(n) => filled += n,
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                    Err(e) => {
                        let _ = tx.send(Err(e));
                        return;
                    }
                }
            }
            if filled == 0 {
                return;
            }
            buf.truncate(filled);
            if tx.send(Ok(buf)).is_err() {
                return; // writer gave up
            }
        }
    });
    let mut done = 0u64;
    let mut last = Instant::now();
    let res = (|| {
        for chunk in rx.iter() {
            let chunk = chunk?;
            dst.write_all(&chunk)?;
            done += chunk.len() as u64;
            if last.elapsed() >= Duration::from_millis(250) {
                progress(done, total);
                last = Instant::now();
            }
        }
        dst.set_len(done)?;
        dst.flush()?;
        if let Some(t) = modified {
            let _ = dst.set_modified(t);
        }
        progress(done, total);
        Ok(())
    })();
    drop(dst);
    let _ = reader.join();
    res
}

/// Rename when on the same drive (instant); otherwise copy, check, then remove the original.
pub fn move_file(from: &Path, to: &Path, progress: Progress) -> std::io::Result<()> {
    // A plain rename would replace an existing file without asking.
    if to.exists() {
        return Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, format!("{} already exists", to.display())));
    }
    if std::fs::rename(from, to).is_ok() {
        return Ok(());
    }
    copy_file(from, to, progress)?;
    std::fs::remove_file(from)
}

fn symlink(target: &Path, link: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    return std::os::windows::fs::symlink_file(target, link);
    #[cfg(unix)]
    return std::os::unix::fs::symlink(target, link);
}

/// FileBot's StandardRenameAction: MOVE, COPY, KEEPLINK, SYMLINK, HARDLINK.
pub fn apply_action(action: &str, from: &Path, to: &Path, progress: Progress) -> std::io::Result<()> {
    match action {
        "copy" => copy_file(from, to, progress),
        "hardlink" => std::fs::hard_link(from, to),
        "symlink" => symlink(from, to),
        "keeplink" => {
            move_file(from, to, progress)?;
            symlink(to, from)
        }
        _ => move_file(from, to, progress),
    }
}

pub fn undo_action(action: &str, src: &Path, dst: &Path) -> std::io::Result<()> {
    match action {
        "copy" | "hardlink" | "symlink" => std::fs::remove_file(dst),
        "keeplink" => {
            std::fs::remove_file(src)?;
            move_file(dst, src, &mut |_, _| {})
        }
        _ => {
            if src.exists() {
                return Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, "original name is taken"));
            }
            move_file(dst, src, &mut |_, _| {})
        }
    }
}

/// "1.4 GB"
pub fn size_text(b: u64) -> String {
    let b = b as f64;
    if b >= 1e9 {
        format!("{:.1} GB", b / 1e9)
    } else if b >= 1e6 {
        format!("{:.0} MB", b / 1e6)
    } else {
        format!("{:.0} KB", b / 1e3)
    }
}

// ---- subtitles and other sidecar files ---------------------------------------------

/// Files beside a video that are named like it and should go with it: (file, what follows the new
/// name, e.g. ".nfo"). Only .nfo files and pictures, and only when that setting is on; subtitles
/// stay where they are. `skip` lists files that are being renamed in their own right.
pub fn sidecars(video: &Path, others: bool, skip: &[PathBuf]) -> Vec<(PathBuf, String)> {
    let (true, Some(dir), Some(stem)) = (others, video.parent(), video.file_stem()) else { return vec![] };
    let stem = stem.to_string_lossy().to_string();
    let prefix = format!("{}.", stem.to_lowercase());
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_file())).map(|e| e.path()).collect();
    v.sort();
    v.into_iter()
        .filter(|p| p != video && !skip.contains(p) && OTHER_SIDECAR_EXT.contains(&ext_lower(p).as_str()))
        .filter_map(|p| {
            let name = p.file_name()?.to_string_lossy().to_string();
            if !name.to_lowercase().starts_with(&prefix) {
                return None;
            }
            let rest = name.get(stem.len()..)?.to_string();
            Some((p, rest))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mr2-tr-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn copies_big_files_with_progress() {
        let d = tmp("copy");
        let (a, b) = (d.join("a.mkv"), d.join("b.mkv"));
        let data: Vec<u8> = (0..(CHUNK * 2 + 12345)).map(|i| (i % 251) as u8).collect();
        std::fs::write(&a, &data).unwrap();
        let mut last = (0, 0);
        copy_file(&a, &b, &mut |d, t| last = (d, t)).unwrap();
        assert_eq!(std::fs::read(&b).unwrap(), data);
        assert_eq!(last, (data.len() as u64, data.len() as u64));
        // Never overwrites, and leaves no half file behind.
        assert!(copy_file(&a, &b, &mut |_, _| {}).is_err());
        assert!(b.exists());
        let c = d.join("c.mkv");
        move_file(&a, &c, &mut |_, _| {}).unwrap();
        assert!(!a.exists() && c.exists());
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// Rough speed check: cargo test --release -- --ignored speed --nocapture
    #[test]
    #[ignore]
    fn speed() {
        let d = tmp("speed");
        let (a, b) = (d.join("a.bin"), d.join("b.bin"));
        std::fs::write(&a, vec![7u8; 1 << 30]).unwrap();
        let t = Instant::now();
        pipe_copy(&a, &b, 1 << 30, &mut |_, _| {}).unwrap();
        println!("pipe_copy: {:.0} MB/s", 1073.7 / t.elapsed().as_secs_f64());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn unc() {
        assert_eq!(unc_server(Path::new(r"\\NAS\Media\TV")).as_deref(), Some("nas"));
        assert_eq!(unc_server(Path::new(r"\\?\UNC\nas\Media")).as_deref(), Some("nas"));
        assert_eq!(unc_server(Path::new(r"C:\Downloads")), None);
    }

    #[test]
    fn subtitles_stay_put() {
        let d = tmp("side");
        for f in ["Dune.2024.mkv", "Dune.2024.en.srt", "Dune.2024.nfo", "Dune.2024-poster.jpg", "English.srt"] {
            std::fs::write(d.join(f), b"x").unwrap();
        }
        assert!(sidecars(&d.join("Dune.2024.mkv"), false, &[]).is_empty());
        let got: Vec<String> = sidecars(&d.join("Dune.2024.mkv"), true, &[]).into_iter().map(|(_, s)| s).collect();
        assert_eq!(got, vec![".nfo"]);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
