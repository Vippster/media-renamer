// Settings and rename history, in the same shape as Media Renamer 1's config.json / history.json.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
pub struct Preset {
    pub name: String,
    /// "auto", "tvmaze", "tmdb_tv", "tvdb" or "tmdb_movie" (Media Renamer 1's source ids).
    pub source: String,
    pub format: String,
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
#[serde(default)]
pub struct Config {
    pub tv_format: String,
    pub movie_format: String,
    pub tmdb_api_key: String,
    pub tvdb_api_key: String,
    pub tvdb_pin: String,
    pub tv_providers: Vec<String>,
    pub movie_providers: Vec<String>,
    pub language: String,
    pub auto_threshold: f32,
    pub action: String,
    pub output_dir: String,
    pub rename_sidecars: bool,
    pub theme: String,
    pub cache_days: u64,
    pub match_auto: bool,
    pub write_metadata: bool,
    /// FileBot's Rename Options → Extension: "preserve" or "override".
    pub extension: String,
    pub presets: Vec<Preset>,
    /// Sort renamed files into the library folders below (after a confirmation).
    pub library_sort: bool,
    /// Library category id ("movies", "tv", "animated_tv" ...) → folder, e.g. \\NAS\Media\TV.
    pub library_folders: BTreeMap<String, String>,
    /// Episodes go into "Show/Season 01/".
    pub library_season_folders: bool,
    /// Ask GitHub for a newer Media Renamer a few seconds after it starts (nothing downloads until Update is pressed).
    pub check_updates: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            tv_format: crate::names::EPISODE_FORMAT.into(),
            movie_format: crate::names::MOVIE_FORMAT.into(),
            tmdb_api_key: String::new(),
            tvdb_api_key: String::new(),
            tvdb_pin: String::new(),
            tv_providers: vec!["tvmaze".into(), "tmdb".into(), "tvdb".into()],
            movie_providers: vec!["tmdb".into()],
            language: "en".into(),
            auto_threshold: 0.85,
            action: "move".into(),
            output_dir: String::new(),
            rename_sidecars: true,
            theme: "midnight".into(),
            cache_days: 7,
            match_auto: false,
            write_metadata: false,
            extension: "preserve".into(),
            presets: vec![],
            library_sort: false,
            library_folders: BTreeMap::new(),
            library_season_folders: true,
            check_updates: true,
        }
    }
}

/// Where settings live: %APPDATA% on Windows, ~/Library/Application Support on a Mac,
/// $XDG_CONFIG_HOME (or ~/.config) elsewhere.
fn appdata() -> PathBuf {
    #[cfg(windows)]
    let dir = std::env::var_os("APPDATA").map(PathBuf::from);
    #[cfg(target_os = "macos")]
    let dir = std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library").join("Application Support"));
    #[cfg(all(unix, not(target_os = "macos")))]
    let dir = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")));
    dir.unwrap_or_else(|| PathBuf::from("."))
}

pub fn home() -> PathBuf {
    appdata().join("MediaRenamer2")
}

impl Config {
    fn path() -> PathBuf {
        home().join("config.json")
    }

    /// Our own settings; on the first run, Media Renamer 1's settings (same keys) are taken over.
    pub fn load() -> Self {
        let read = |p: PathBuf| std::fs::read_to_string(p).ok().and_then(|t| Self::parse(&t).ok());
        read(Self::path()).or_else(Self::import_v1).unwrap_or_default()
    }

    /// A file saved by Notepad or PowerShell can start with a byte-order mark, which JSON doesn't allow.
    fn parse(text: &str) -> Result<Self, String> {
        serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())
    }

    /// Like load, but a config.json that exists and can't be read is an error instead of the defaults,
    /// so the installer never saves defaults over someone's settings.
    pub fn load_strict() -> Result<Self, String> {
        match std::fs::read_to_string(Self::path()) {
            Ok(t) => Self::parse(&t).map_err(|e| format!("config.json can't be read: {e}")),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::import_v1().unwrap_or_default()),
            Err(e) => Err(format!("config.json can't be read: {e}")),
        }
    }

    pub fn import_v1() -> Option<Self> {
        let t = std::fs::read_to_string(appdata().join("MediaRenamer").join("config.json")).ok()?;
        let mut c: Config = serde_json::from_str(&t).ok()?;
        // Media Renamer 1 themes are kept; its "classic" default becomes this app's dark look.
        if !crate::theme::NAMES.contains(&c.theme.as_str()) || c.theme == "classic" {
            c.theme = "midnight".into();
        }
        Some(c)
    }

    pub fn save(&self) -> Result<(), String> {
        write_atomic(&Self::path(), &serde_json::to_string_pretty(self).map_err(|e| e.to_string())?)
    }

    pub fn api(&self) -> crate::sources::Api {
        crate::sources::Api {
            tmdb_key: self.tmdb_api_key.clone(),
            tvdb_key: self.tvdb_api_key.clone(),
            tvdb_pin: self.tvdb_pin.clone(),
            language: self.language.clone(),
            cache_dir: Some(home().join("cache")),
            cache_days: self.cache_days,
        }
    }

    pub fn library(&self) -> crate::library::Settings {
        crate::library::Settings {
            folders: self.library_folders.clone(),
            season_folders: self.library_season_folders,
        }
    }

    pub fn library_ready(&self) -> bool {
        self.library_folders.values().any(|p| !p.trim().is_empty())
    }

    /// Enabled TV sources in lookup order.
    pub fn tv_order(&self) -> Vec<crate::sources::Source> {
        self.tv_providers.iter().filter_map(|id| crate::sources::Source::tv_from_id(id)).collect()
    }
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Op {
    pub src: String,
    pub dst: String,
    pub action: String,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Batch {
    pub id: u64,
    pub time: String,
    pub ops: Vec<Op>,
}

/// Writes a settings file so that a crash, power cut or full disk never leaves it half written: the text goes
/// into a .tmp file beside it first, which then replaces the old file in one step.
fn write_atomic(path: &Path, text: &str) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("tmp");
    let res = (|| {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, path)
    })();
    if res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    res.map_err(|e| e.to_string())
}

fn history_path() -> PathBuf {
    home().join("history.json")
}

pub fn load_history() -> Vec<Batch> {
    load_history_from(&history_path())
}

/// The rename history (what Undo uses). A file that can't be read is kept as history.json.bad, so the next
/// save doesn't replace the only copy.
fn load_history_from(path: &Path) -> Vec<Batch> {
    let Ok(text) = std::fs::read_to_string(path) else { return vec![] };
    match serde_json::from_str(&text) {
        Ok(h) => h,
        Err(_) => {
            let _ = std::fs::copy(path, path.with_extension("json.bad"));
            vec![]
        }
    }
}

pub fn save_history(h: &[Batch]) -> Result<(), String> {
    save_history_to(&history_path(), h)
}

fn save_history_to(path: &Path, h: &[Batch]) -> Result<(), String> {
    write_atomic(path, &serde_json::to_string_pretty(h).map_err(|e| e.to_string())?)
}

/// "YYYY-MM-DD HH:MM:SS" in UTC (no time-zone database here).
pub fn now_text() -> (u64, String) {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let (days, rem) = (secs / 86_400, secs % 86_400);
    // Civil date from days since 1970 (Howard Hinnant's algorithm).
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    (secs, format!("{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02} UTC", rem / 3600, rem % 3600 / 60, rem % 60))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_v1_config() {
        let v1 = r#"{"tv_format":"{n} - {s00e00} - {t}","movie_format":"{n} ({y})","tmdb_api_key":"k","tv_providers":["tmdb","tvmaze"],
            "auto_threshold":0.9,"action":"copy","theme":"forest","ui_version":2,"parser":"builtin"}"#;
        let c: Config = serde_json::from_str(v1).unwrap();
        assert_eq!(c.movie_format, "{n} ({y})");
        assert_eq!(c.tv_order(), vec![crate::sources::Source::TmdbTv, crate::sources::Source::TvMaze]);
        assert_eq!((c.action.as_str(), c.auto_threshold, c.cache_days), ("copy", 0.9, 7));
    }

    /// A settings file from 2.0.0 has no check_updates: update checks are on for it.
    #[test]
    fn reads_a_config_with_a_byte_order_mark() {
        let c = Config::parse("\u{feff}{\"theme\":\"forest\"}").unwrap();
        assert_eq!(c.theme, "forest");
        assert!(Config::parse("{not json").is_err());
    }

    #[test]
    fn reads_2_0_0_config() {
        let old = r#"{"tv_format":"{n} - {s00e00} - {t}","action":"move","library_sort":true,"library_folders":{"tv":"Z:\\TV"},"library_season_folders":true}"#;
        let c: Config = serde_json::from_str(old).unwrap();
        assert!(c.check_updates);
        assert!(c.library_sort);
        let off: Config = serde_json::from_str(r#"{"check_updates":false}"#).unwrap();
        assert!(!off.check_updates);
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mr2-cfg-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn batch(id: u64) -> Batch {
        Batch { id, time: "t".into(), ops: vec![Op { src: format!("a{id}"), dst: format!("b{id}"), action: "move".into() }] }
    }

    #[test]
    fn history_saves_replace_the_file_whole() {
        let d = tmp("hist");
        let p = d.join("history.json");
        save_history_to(&p, &[batch(1)]).unwrap();
        save_history_to(&p, &[batch(1), batch(2)]).unwrap();
        let back = load_history_from(&p);
        assert_eq!(back.iter().map(|b| b.id).collect::<Vec<_>>(), vec![1, 2]);
        assert!(!d.join("history.tmp").exists(), "no .tmp left behind");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn unreadable_history_is_kept_aside() {
        let d = tmp("bad");
        let p = d.join("history.json");
        std::fs::write(&p, "[{\"id\": 1, \"ti").unwrap(); // cut off half way, as an old non-atomic save could leave it
        assert!(load_history_from(&p).is_empty());
        assert_eq!(std::fs::read_to_string(d.join("history.json.bad")).unwrap(), "[{\"id\": 1, \"ti");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn failed_save_leaves_the_old_file() {
        let d = tmp("fail");
        let p = d.join("history.json");
        save_history_to(&p, &[batch(1)]).unwrap();
        // A folder where the .tmp file should go makes the write fail before anything is replaced.
        std::fs::create_dir(d.join("history.tmp")).unwrap();
        assert!(save_history_to(&p, &[batch(1), batch(2)]).is_err());
        assert_eq!(load_history_from(&p).len(), 1);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn date_text() {
        assert!(now_text().1.ends_with(" UTC"));
    }
}
