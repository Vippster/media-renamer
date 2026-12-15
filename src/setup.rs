// The Windows installer's way into the settings. Setup asks where the library folders are and for
// API keys, then hands the answers over in a small "key=value" file, one per line:
//   MediaRenamer2.exe --setup-export <file>  writes the current settings, so Setup can fill in its pages
//   MediaRenamer2.exe --setup-apply <file>   merges Setup's answers into config.json and deletes the file
// Neither opens a window. Everything else in config.json (themes, formats, history) is left alone.
use crate::config::Config;
use std::path::Path;

/// The keys Setup knows, besides one "folder.<category>" line per library category.
const KEYS: [&str; 3] = ["tmdb_api_key", "tvdb_api_key", "tvdb_pin"];

fn key_mut<'a>(c: &'a mut Config, key: &str) -> Option<&'a mut String> {
    match key {
        "tmdb_api_key" => Some(&mut c.tmdb_api_key),
        "tvdb_api_key" => Some(&mut c.tvdb_api_key),
        "tvdb_pin" => Some(&mut c.tvdb_pin),
        _ => None,
    }
}

/// One line per value. A value can't hold a line break, so those are dropped.
pub fn export_text(c: &Config) -> String {
    let clean = |v: &str| v.replace(['\r', '\n'], "");
    let mut out = String::new();
    for (id, _) in crate::library::CATEGORIES {
        let v = c.library_folders.get(id).map(String::as_str).unwrap_or("");
        out.push_str(&format!("folder.{id}={}\n", clean(v)));
    }
    for (k, v) in KEYS.into_iter().zip([&c.tmdb_api_key, &c.tvdb_api_key, &c.tvdb_pin]) {
        out.push_str(&format!("{k}={}\n", clean(v)));
    }
    out
}

/// Setup's answers. With "mode=replace" (Setup read the settings first) an empty answer clears that
/// value; otherwise only answers that were filled in change anything. Unknown lines are ignored.
/// Library sorting is switched on when the library had no folders and now has some.
pub fn apply_text(c: &mut Config, text: &str) {
    let text = text.trim_start_matches('\u{feff}');
    let replace = text.lines().any(|l| l.trim() == "mode=replace");
    let had_library = c.library_ready();
    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else { continue };
        let (k, v) = (k.trim(), v.trim());
        if v.is_empty() && !replace {
            continue;
        }
        if let Some(id) = k.strip_prefix("folder.") {
            if !crate::library::CATEGORIES.iter().any(|(i, _)| *i == id) {
                continue;
            }
            if v.is_empty() {
                c.library_folders.remove(id);
            } else {
                c.library_folders.insert(id.to_string(), v.to_string());
            }
        } else if let Some(slot) = key_mut(c, k) {
            *slot = v.to_string();
        }
    }
    if !had_library && c.library_ready() {
        c.library_sort = true;
    }
}

/// Runs --setup-export or --setup-apply if one was asked for. Returns the exit code, or None to start
/// the app as usual.
pub fn run(args: &[String]) -> Option<i32> {
    let arg = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1));
    if let Some(file) = arg("--setup-export") {
        let Ok(c) = Config::load_strict() else { return Some(1) };
        // With a byte-order mark, so Setup reads the file as UTF-8.
        return Some(match std::fs::write(file, format!("\u{feff}{}", export_text(&c))) {
            Ok(()) => 0,
            Err(_) => 1,
        });
    }
    if let Some(file) = arg("--setup-apply") {
        let text = std::fs::read_to_string(Path::new(file)).unwrap_or_default();
        // Settings that can't be read are left as they are, rather than replaced by the defaults.
        let code = match Config::load_strict() {
            Ok(mut c) if !text.is_empty() => {
                apply_text(&mut c, &text);
                if c.save().is_ok() { 0 } else { 1 }
            }
            _ => 1,
        };
        // The file can hold API keys, so it doesn't stay behind.
        let _ = std::fs::remove_file(file);
        return Some(code);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_lists_every_category_and_key() {
        let mut c = Config::default();
        c.library_folders.insert("tv".into(), r"\\NAS\Media\TV".into());
        c.tmdb_api_key = "abc".into();
        let t = export_text(&c);
        assert!(t.contains("folder.tv=\\\\NAS\\Media\\TV\n"));
        assert!(t.contains("folder.animated_movies=\n"));
        assert!(t.contains("tmdb_api_key=abc\n"));
        assert!(t.contains("tvdb_pin=\n"));
        assert_eq!(t.lines().count(), crate::library::CATEGORIES.len() + KEYS.len());
    }

    #[test]
    fn export_then_apply_round_trips() {
        let mut c = Config::default();
        c.library_folders.insert("movies".into(), r"D:\Movies".into());
        c.library_folders.insert("anime".into(), r"\\NAS\Anime = Shows".into());
        c.tvdb_api_key = "k=1".into();
        let mut back = Config::default();
        apply_text(&mut back, &format!("\u{feff}mode=replace\n{}", export_text(&c)));
        assert_eq!(back.library_folders, c.library_folders);
        assert_eq!(back.tvdb_api_key, "k=1");
    }

    #[test]
    fn fresh_install_turns_on_sorting_and_keeps_the_rest() {
        let mut c = Config::default();
        c.theme = "forest".into();
        apply_text(&mut c, "mode=replace\r\nfolder.movies=D:\\Movies\r\nfolder.tv=\r\ntmdb_api_key= key \r\n");
        assert_eq!(c.library_folders.get("movies").unwrap(), "D:\\Movies");
        assert!(!c.library_folders.contains_key("tv"));
        assert_eq!(c.tmdb_api_key, "key");
        assert!(c.library_sort);
        assert_eq!(c.theme, "forest");
    }

    #[test]
    fn skipped_pages_change_nothing() {
        let mut c = Config::default();
        apply_text(&mut c, "mode=replace\nfolder.movies=\ntmdb_api_key=\n");
        assert!(c.library_folders.is_empty());
        assert!(!c.library_sort);
    }

    #[test]
    fn replace_clears_but_merge_keeps() {
        let mut c = Config::default();
        c.library_folders.insert("tv".into(), "T:".into());
        c.tmdb_api_key = "old".into();
        c.library_sort = false; // turned off by hand: an update mustn't turn it back on
        let mut merged = c.clone();
        apply_text(&mut merged, "folder.tv=\ntmdb_api_key=\nfolder.movies=M:\n");
        assert_eq!(merged.library_folders.get("tv").unwrap(), "T:");
        assert_eq!(merged.tmdb_api_key, "old");
        assert!(!merged.library_sort);
        apply_text(&mut c, "mode=replace\nfolder.tv=\ntmdb_api_key=\n");
        assert!(c.library_folders.is_empty());
        assert_eq!(c.tmdb_api_key, "");
    }

    #[test]
    fn unknown_lines_are_ignored() {
        let mut c = Config::default();
        apply_text(&mut c, "mode=replace\nfolder.music=X:\ntheme=classic\nnonsense\n");
        assert!(c.library_folders.is_empty());
        assert_eq!(c.theme, "midnight");
    }
}
