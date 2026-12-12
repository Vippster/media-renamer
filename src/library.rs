// Sorting renamed files into the media library (Movies, TV Shows, Animated TV, Anime, ...), for example
// the share folders of a media server on a NAS. Nothing here moves files: it only works out where each
// file would go, so the person can confirm the whole plan first.
use crate::names::Kind;
use crate::sources::Traits;
use regex::Regex;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// Library categories: (id kept in config.json, label shown).
pub const CATEGORIES: [(&str, &str); 6] = [
    ("movies", "Movies"),
    ("animated_movies", "Animated Movies"),
    ("tv", "TV Shows"),
    ("animated_tv", "Animated TV"),
    ("anime", "Anime"),
    ("documentaries", "Documentaries"),
];

pub fn label(id: &str) -> &'static str {
    CATEGORIES.iter().find(|(i, _)| *i == id).map_or("?", |(_, l)| l)
}

pub fn is_tv(id: &str) -> bool {
    matches!(id, "tv" | "animated_tv" | "anime")
}

/// What the lookup found about a matched file, kept so it can be sorted.
#[derive(Clone, Debug, PartialEq)]
pub struct Info {
    pub kind: Kind,
    pub traits: Traits,
    /// The show name, or "Title (Year)" for a movie.
    pub title: String,
    pub season: u32,
}

/// The library settings (a copy of the relevant parts of Config).
#[derive(Clone, Debug, Default)]
pub struct Settings {
    pub folders: BTreeMap<String, String>,
    pub season_folders: bool,
}

impl Settings {
    pub fn root(&self, category: &str) -> Option<PathBuf> {
        self.folders.get(category).map(|p| p.trim()).filter(|p| !p.is_empty()).map(PathBuf::from)
    }
}

/// Preferred categories for a file, best first; the first one with a folder set is used.
fn chain(info: &Info) -> &'static [&'static str] {
    let t = info.traits;
    match info.kind {
        Kind::Episode if t.anime => &["anime", "animated_tv", "tv"],
        Kind::Episode if t.animated => &["animated_tv", "tv"],
        Kind::Episode if t.documentary => &["documentaries", "tv"],
        Kind::Episode => &["tv"],
        Kind::Movie if t.animated => &["animated_movies", "movies"],
        Kind::Movie if t.documentary => &["documentaries", "movies"],
        Kind::Movie => &["movies"],
    }
}

/// The category a file goes to: the best match that has a folder set, else the best match.
pub fn category_for(info: &Info, s: &Settings) -> &'static str {
    let c = chain(info);
    c.iter().copied().find(|id| s.root(id).is_some()).unwrap_or(c[0])
}

static TAGS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[[^\]]*\]|\{[^}]*\}").unwrap());
static YEAR_END: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\(?\b(?:19|20)\d{2}\)?\s*$").unwrap());
static SEASON_DIR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(?:season|series|staffel|saison|s)[ ._-]*0*(\d{1,4})$").unwrap());

/// Letters and digits only, lower case: "Doctor Who (2005)" and "doctor.who.2005" compare equal.
fn norm(s: &str) -> String {
    let s = s.replace('&', "and");
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// The name without [tags] and without a trailing year.
fn base(s: &str) -> String {
    let s = TAGS.replace_all(s, " ");
    norm(&YEAR_END.replace(s.trim(), ""))
}

/// Reads folder listings once per plan (a NAS can be slow to list).
#[derive(Default)]
pub struct Lister {
    cache: HashMap<PathBuf, Vec<String>>,
    reach: HashMap<PathBuf, bool>,
    exists: HashMap<PathBuf, bool>,
}

impl Lister {
    /// Sub-folder names, sorted.
    pub fn dirs(&mut self, p: &Path) -> &[String] {
        self.cache.entry(p.to_path_buf()).or_insert_with(|| {
            let mut v: Vec<String> = std::fs::read_dir(p)
                .into_iter()
                .flatten()
                .flatten()
                .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
                .map(|e| e.file_name().to_string_lossy().to_string())
                .filter(|n| !n.starts_with('.') && !n.starts_with('@') && !n.starts_with('#'))
                .collect();
            v.sort_by_key(|n| n.to_lowercase());
            v
        })
    }

    /// An existing folder for this name: same name first, then the same name ignoring a year or [tags].
    pub fn find(&mut self, parent: &Path, name: &str) -> Option<String> {
        let (n, b) = (norm(name), base(name));
        let dirs = self.dirs(parent);
        dirs.iter().find(|d| norm(d) == n).or_else(|| dirs.iter().find(|d| !b.is_empty() && base(d) == b)).cloned()
    }

    /// An existing season folder ("Season 1", "Season 01", "S01", "Specials" for season 0).
    pub fn find_season(&mut self, show: &Path, season: u32) -> Option<String> {
        self.dirs(show)
            .iter()
            .find(|d| {
                if season == 0 && d.eq_ignore_ascii_case("specials") {
                    return true;
                }
                SEASON_DIR.captures(d).and_then(|c| c[1].parse::<u32>().ok()) == Some(season)
            })
            .cloned()
    }

    /// Whether a file is already there (asked once: the confirmation is redrawn many times a second).
    pub fn exists(&mut self, p: &Path) -> bool {
        *self.exists.entry(p.to_path_buf()).or_insert_with(|| p.exists())
    }

    pub fn reachable(&mut self, root: &Path) -> bool {
        *self.reach.entry(root.to_path_buf()).or_insert_with(|| root.is_dir())
    }
}

pub fn season_name(season: u32) -> String {
    if season == 0 { "Specials".into() } else { format!("Season {season:02}") }
}

/// A folder name made from a title: no characters Windows refuses, no slashes.
pub fn folder_name(title: &str) -> String {
    crate::names::clean_path(&title.replace(": ", " - ").replace('/', "-"))
}

/// What to do with a TV show that has no folder yet.
#[derive(Clone, Debug, PartialEq)]
pub enum ShowChoice {
    Create,
    Existing(String),
    Skip,
}

/// Where one file would go.
#[derive(Clone, Debug, PartialEq)]
pub struct Dest {
    pub root: PathBuf,
    pub to: PathBuf,
    /// Set when this needs a new TV show folder: the key for its ShowChoice.
    pub new_show: Option<NewShow>,
    /// Any folder on the way doesn't exist yet (season folder, movie folder ...).
    pub new_folder: bool,
    /// The person chose to skip this new show: the file stays where it is.
    pub skipped: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NewShow {
    pub root: PathBuf,
    pub folder: String,
}

/// Work out the destination of one file.
/// `file_name` is the new name with extension; `user_dirs` are folders the rename format itself made
/// (e.g. "{n}/Season {s}/..."), which are used instead of the automatic show/season/movie folders.
pub fn resolve(
    info: &Info,
    category: &str,
    file_name: &str,
    user_dirs: &[String],
    s: &Settings,
    choices: &HashMap<NewShow, ShowChoice>,
    ls: &mut Lister,
) -> Result<Dest, String> {
    let root = s.root(category).ok_or_else(|| format!("No folder set for {} (Preferences → Library)", label(category)))?;
    if !ls.reachable(&root) {
        return Err(format!("Can't reach {}", root.display()));
    }
    let mut dirs: Vec<String> = vec![];
    let mut new_show = None;
    let mut new_folder = false;
    if is_tv(category) {
        let (wanted, rest): (String, Vec<String>) = match user_dirs.split_first() {
            Some((first, rest)) => (first.clone(), rest.to_vec()),
            None => (folder_name(&info.title), vec![]),
        };
        let show = match ls.find(&root, &wanted) {
            Some(existing) => existing,
            None => {
                let key = NewShow { root: root.clone(), folder: wanted.clone() };
                let choice = choices.get(&key).cloned().unwrap_or(ShowChoice::Create);
                new_show = Some(key);
                match choice {
                    ShowChoice::Create => {
                        new_folder = true;
                        wanted
                    }
                    ShowChoice::Existing(name) => name,
                    ShowChoice::Skip => {
                        return Ok(Dest { to: root.join(&wanted), root, new_show, new_folder: false, skipped: true });
                    }
                }
            }
        };
        let show_dir = root.join(&show);
        dirs.push(show);
        if user_dirs.is_empty() {
            if s.season_folders {
                match ls.find_season(&show_dir, info.season) {
                    Some(d) => dirs.push(d),
                    None => {
                        new_folder = true;
                        dirs.push(season_name(info.season));
                    }
                }
            }
        } else {
            let mut at = show_dir;
            for d in rest {
                let d = ls.find(&at, &d).unwrap_or(d);
                at = at.join(&d);
                dirs.push(d);
            }
        }
    } else {
        let mut at = root.clone();
        let wanted: Vec<String> = if !user_dirs.is_empty() {
            user_dirs.to_vec()
        } else if info.kind == Kind::Movie {
            // Movies go straight into the Movies folder. No folder is made for them, but if the
            // movie already has one there ("Dune (2021)/"), it goes in that.
            if let Some(existing) = ls.find(&root, &folder_name(&info.title)) {
                dirs.push(existing);
            }
            vec![]
        } else if info.kind == Kind::Episode {
            // An episode filed under Movies/Documentaries still gets its show folder.
            vec![folder_name(&info.title)]
        } else {
            vec![]
        };
        for d in wanted {
            let d = match ls.find(&at, &d) {
                Some(e) => e,
                None => {
                    new_folder = true;
                    d
                }
            };
            at = at.join(&d);
            dirs.push(d);
        }
    }
    let mut to = root.clone();
    for d in &dirs {
        to.push(d);
    }
    to.push(file_name);
    if ls.exists(&to) {
        return Err(format!("Already in the library: {}", to.display()));
    }
    Ok(Dest { root, to, new_show, new_folder, skipped: false })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mr2-lib-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn settings(root: &Path) -> Settings {
        let mut folders = BTreeMap::new();
        for (id, _) in CATEGORIES {
            let p = root.join(id);
            std::fs::create_dir_all(&p).unwrap();
            folders.insert(id.to_string(), p.display().to_string());
        }
        Settings { folders, season_folders: true }
    }

    #[test]
    fn picks_categories() {
        let mut s = Settings::default();
        let ep = |t: Traits| Info { kind: Kind::Episode, traits: t, title: "X".into(), season: 1 };
        let anime = Traits { animated: true, anime: true, documentary: false };
        // Only TV set: everything TV goes there.
        s.folders.insert("tv".into(), "/nas/tv".into());
        assert_eq!(category_for(&ep(anime), &s), "tv");
        s.folders.insert("animated_tv".into(), "/nas/cartoons".into());
        assert_eq!(category_for(&ep(anime), &s), "animated_tv");
        s.folders.insert("anime".into(), "/nas/anime".into());
        assert_eq!(category_for(&ep(anime), &s), "anime");
        assert_eq!(category_for(&ep(Traits::default()), &s), "tv");
        let movie = Info { kind: Kind::Movie, traits: Traits { animated: true, ..Default::default() }, title: "Up (2009)".into(), season: 0 };
        assert_eq!(category_for(&movie, &s), "animated_movies");
    }

    #[test]
    fn finds_existing_folders() {
        let root = tmp("find");
        for d in ["Doctor Who (2005)", "The Office [US]", "Breaking Bad"] {
            std::fs::create_dir_all(root.join(d)).unwrap();
        }
        std::fs::create_dir_all(root.join("Breaking Bad").join("Season 1")).unwrap();
        let mut ls = Lister::default();
        assert_eq!(ls.find(&root, "Doctor Who").as_deref(), Some("Doctor Who (2005)"));
        assert_eq!(ls.find(&root, "doctor who (2005)").as_deref(), Some("Doctor Who (2005)"));
        assert_eq!(ls.find(&root, "The Office").as_deref(), Some("The Office [US]"));
        assert_eq!(ls.find(&root, "Lost"), None);
        assert_eq!(ls.find_season(&root.join("Breaking Bad"), 1).as_deref(), Some("Season 1"));
        assert_eq!(ls.find_season(&root.join("Breaking Bad"), 2), None);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn plans_destinations() {
        let root = tmp("plan");
        let s = settings(&root);
        std::fs::create_dir_all(root.join("tv").join("Breaking Bad").join("Season 1")).unwrap();
        let mut ls = Lister::default();
        let mut choices = HashMap::new();
        let ep = |title: &str, season| Info { kind: Kind::Episode, traits: Traits::default(), title: title.into(), season };

        // Existing show and season folder: no question.
        let d = resolve(&ep("Breaking Bad", 1), "tv", "Breaking Bad - S01E01 - Pilot.mkv", &[], &s, &choices, &mut ls).unwrap();
        assert_eq!(d.to, root.join("tv/Breaking Bad/Season 1/Breaking Bad - S01E01 - Pilot.mkv"));
        assert_eq!((d.new_show.is_some(), d.new_folder), (false, false));

        // Existing show, new season: a new season folder but no show question.
        let d = resolve(&ep("Breaking Bad", 2), "tv", "x.mkv", &[], &s, &choices, &mut ls).unwrap();
        assert_eq!(d.to, root.join("tv/Breaking Bad/Season 02/x.mkv"));
        assert!(d.new_show.is_none() && d.new_folder);

        // New show: asks; Create by default, can be put in an existing folder or skipped.
        let d = resolve(&ep("Severance", 1), "tv", "s.mkv", &[], &s, &choices, &mut ls).unwrap();
        let key = d.new_show.clone().unwrap();
        assert_eq!(key.folder, "Severance");
        assert_eq!(d.to, root.join("tv/Severance/Season 01/s.mkv"));
        choices.insert(key.clone(), ShowChoice::Existing("Breaking Bad".into()));
        let d = resolve(&ep("Severance", 1), "tv", "s.mkv", &[], &s, &choices, &mut ls).unwrap();
        assert_eq!(d.to, root.join("tv/Breaking Bad/Season 1/s.mkv"));
        choices.insert(key, ShowChoice::Skip);
        assert!(resolve(&ep("Severance", 1), "tv", "s.mkv", &[], &s, &choices, &mut ls).unwrap().skipped);

        // Movies go straight into Movies; no new folder, but an existing one for the movie is used.
        let m = Info { kind: Kind::Movie, traits: Traits::default(), title: "Alien: Romulus (2024)".into(), season: 0 };
        let d = resolve(&m, "movies", "Alien - Romulus (2024).mkv", &[], &s, &choices, &mut ls).unwrap();
        assert_eq!(d.to, root.join("movies/Alien - Romulus (2024).mkv"));
        assert!(d.new_show.is_none() && !d.new_folder);
        std::fs::create_dir_all(root.join("movies/Dune (2021)")).unwrap();
        let mut ls = Lister::default();
        let dune = Info { kind: Kind::Movie, traits: Traits::default(), title: "Dune (2021)".into(), season: 0 };
        let d = resolve(&dune, "movies", "Dune (2021).mkv", &[], &s, &choices, &mut ls).unwrap();
        assert_eq!(d.to, root.join("movies/Dune (2021)/Dune (2021).mkv"));
        assert!(!d.new_folder);

        // A format that makes its own folders is followed.
        let d = resolve(&ep("Breaking Bad", 1), "tv", "e.mkv", &["Breaking Bad".into(), "Season 1".into()], &s, &choices, &mut ls).unwrap();
        assert_eq!(d.to, root.join("tv/Breaking Bad/Season 1/e.mkv"));

        // No folder set / folder unreachable.
        let empty = Settings::default();
        assert!(resolve(&ep("Breaking Bad", 1), "tv", "x.mkv", &[], &empty, &choices, &mut ls).is_err());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
