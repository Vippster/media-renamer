// Settings and rename history, in the same shape as Media Renamer 1's config.json / history.json.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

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
        let read = |p: PathBuf| std::fs::read_to_string(p).ok().and_then(|t| serde_json::from_str::<Config>(&t).ok());
        read(Self::path()).or_else(Self::import_v1).unwrap_or_default()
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
        let p = Self::path();
        std::fs::create_dir_all(home()).map_err(|e| e.to_string())?;
        let tmp = p.with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(self).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        std::fs::rename(tmp, p).map_err(|e| e.to_string())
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

fn history_path() -> PathBuf {
    home().join("history.json")
}

pub fn load_history() -> Vec<Batch> {
    std::fs::read_to_string(history_path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

pub fn save_history(h: &[Batch]) {
    let _ = std::fs::create_dir_all(home());
    let _ = std::fs::write(history_path(), serde_json::to_string_pretty(h).unwrap_or_default());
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

    #[test]
    fn date_text() {
        assert!(now_text().1.ends_with(" UTC"));
    }
}
