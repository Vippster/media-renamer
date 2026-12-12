// File-name parsing, rename formats and file-name cleanup (rules in MECHANICS.md).
use regex::Regex;
use std::collections::HashMap;
use std::sync::LazyLock;

pub const EPISODE_FORMAT: &str = "{n} - {s00e00} - {t}";
pub const MOVIE_FORMAT: &str = "{n.colon(' - ')} ({y})";

// Ordered like SeasonEpisodeMatcher.<init>: spelled-out words, SxxEyy, 1x02, then 1.02.
// shortcut: Rust regex has no look-behind, so boundaries use \b; the loose 102 / 01-02 / "1of3" forms are left out.
static SXE: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        r"(?i)\b(?:season|series)[^a-z0-9]{0,3}(\d{1,4})[^a-z0-9]{0,3}episode[^a-z0-9]{0,3}(\d{1,3})\b",
        r"(?i)\bS(\d{1,2}|\d{4})[^a-z0-9]{0,3}(?:ep|e|p)(\d{1,3})",
        r"(?i)\b(\d{1,2})x(\d{2,3})\b",
        r"\b(\d{1,2})\.(\d{2})\b",
    ]
    .iter()
    .map(|p| Regex::new(p).unwrap())
    .collect()
});
static BRACKETS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[[^\]]*\]|\{[^}]*\}").unwrap());
static YEAR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\(?\b((?:19|20)\d{2})\b\)?").unwrap());
// shortcut: a short list of release tags; FileBot uses large downloaded word lists. Extend if titles keep junk.
static TAGS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(480p|576p|720p|1080p|1080i|2160p|4k|uhd|bluray|blu-ray|bdrip|brrip|web-?dl|webrip|web|hdtv|dvdrip|dvd|xvid|x264|x265|h\.?264|h\.?265|hevc|aac|ac3|dts|proper|repack|extended|unrated|remastered|hdr|10bit)\b").unwrap()
});
static NAME_YEAR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(.+)\b[(]?((?:19|20)\d{2})[)]?$").unwrap());

/// Spaces for dots/underscores, no [group] tags, trimmed of separators.
fn tidy(s: &str) -> String {
    let s = BRACKETS.replace_all(s, " ").replace(['.', '_'], " ");
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    s.trim_matches(|c: char| c == '-' || c == ' ' || c == '(').to_string()
}

/// "Show.Name.S01E02.720p" -> ("Show Name", 1, 2)
pub fn parse_episode(stem: &str) -> Option<(String, u32, u32)> {
    // '_' counts as a word character for \b, so read it as a space (same length, same offsets).
    let stem = &stem.replace('_', " ");
    for re in SXE.iter() {
        // The original refuses "1.02" right after a year and a dot ("2010.05"): (?<!\p{Alnum}|\d{4}[.]).
        let after_year = |at: usize| at >= 5 && stem[..at].ends_with('.') && stem[at - 5..at - 1].bytes().all(|b| b.is_ascii_digit());
        if let Some(c) = re.captures_iter(stem).find(|c| !after_year(c.get(0).unwrap().start())) {
            let start = c.get(0).unwrap().start();
            return Some((tidy(&stem[..start]), c[1].parse().ok()?, c[2].parse().ok()?));
        }
    }
    None
}

/// "Movie.Name.2010.1080p.BluRay" -> ("Movie Name", Some(2010))
pub fn parse_movie(stem: &str) -> (String, Option<u32>) {
    let clean = BRACKETS.replace_all(stem, " ").replace(['.', '_'], " ");
    // The last year that isn't the very start of the name ("2012 (2009)" keeps "2012").
    if let Some(m) = YEAR.captures_iter(&clean).filter(|c| c.get(0).unwrap().start() > 0).last() {
        let start = m.get(0).unwrap().start();
        return (tidy(&clean[..start]), m[1].parse().ok());
    }
    let cut = TAGS.find(&clean).map_or(clean.len(), |m| m.start());
    (tidy(&clean[..cut]), None)
}

/// A typed search like "Avatar 2009" -> ("Avatar", Some(2009)), as TMDbClient.searchMovie splits it.
pub fn split_name_year(q: &str) -> (String, Option<u32>) {
    match NAME_YEAR.captures(q.trim()) {
        Some(c) => (c[1].trim().to_string(), c[2].parse().ok()),
        None => (q.trim().to_string(), None),
    }
}

/// Expand {name.method(args)} and {'text'+name} parts. A part with a missing value becomes empty.
pub fn format(expr: &str, vals: &HashMap<&str, String>) -> String {
    let mut out = String::new();
    let mut rest = expr;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let Some(close) = rest[open..].find('}') else { break };
        out.push_str(&eval(&rest[open + 1..open + close], vals).unwrap_or_default());
        rest = &rest[open + close + 1..];
    }
    out.push_str(rest);
    out
}

fn eval(inner: &str, vals: &HashMap<&str, String>) -> Option<String> {
    let mut out = String::new();
    for part in split_outside_quotes(inner, '+') {
        let part = part.trim();
        if let Some(lit) = part.strip_prefix('\'').and_then(|p| p.strip_suffix('\'')) {
            out.push_str(lit);
            continue;
        }
        let mut calls = split_outside_quotes(part, '.').into_iter();
        let mut v = vals.get(calls.next()?.trim())?.clone();
        if v.is_empty() {
            return None;
        }
        for call in calls {
            let (name, arg) = match call.find('(') {
                Some(i) => (&call[..i], call[i + 1..].trim_end_matches(')').trim().trim_matches('\'')),
                None => (call.as_str(), ""),
            };
            v = match name {
                "colon" => v.split(':').map(str::trim).collect::<Vec<_>>().join(arg),
                "space" => v.replace(' ', arg),
                "lower" => v.to_lowercase(),
                "upper" => v.to_uppercase(),
                "pad" => format!("{:0>w$}", v, w = arg.parse().unwrap_or(2)),
                _ => v,
            };
        }
        out.push_str(&v);
    }
    Some(out)
}

fn split_outside_quotes(s: &str, sep: char) -> Vec<String> {
    let (mut parts, mut cur, mut quoted, mut depth) = (vec![], String::new(), false, 0);
    for ch in s.chars() {
        match ch {
            '\'' => quoted = !quoted,
            '(' if !quoted => depth += 1,
            ')' if !quoted => depth -= 1,
            c if c == sep && !quoted && depth == 0 => {
                parts.push(std::mem::take(&mut cur));
                continue;
            }
            _ => {}
        }
        cur.push(ch);
    }
    parts.push(cur);
    parts
}

/// Remove characters Windows refuses, per folder level (FileUtilities.ILLEGAL_CHARACTERS).
pub fn clean_path(name: &str) -> String {
    name.split('/')
        .map(|seg| {
            let s: String = seg.chars().filter(|c| !"\\:*?\"<>|".contains(*c) && !c.is_control()).collect();
            s.trim_end_matches([' ', '.']).trim_start().to_string()
        })
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("/")
}

// ---- Smart Mode "Autodetect" (net.filebot.media.AutoDetection) ------------

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Episode,
    Movie,
}

pub const EPISODE_EXAMPLES: &[&str] =
    &["{n} - {s00e00} - {t}", "{n} - {sxe} - {t}", "{n} [{airdate}] {t}", "{n.space('.').lower()}.{s}{e.pad(2)}", "{n}/{'Season '+s}/{n} - {s00e00} - {t}"];
pub const MOVIE_EXAMPLES: &[&str] = &["{n.colon(' - ')} ({y})", "{ny}/{ny}", "{n.space('.')}.{y}"];

// AutoDetection.<clinit> patterns.
static MOVIE_FOLDER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)Movies").unwrap());
static SERIES_FOLDER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)TV.Shows|TV.Series|Season.[0-9]+").unwrap());
static AD_YEAR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\D(?:19|20)\d{2}\D").unwrap());
static EPISODE_NUMBERS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b\d{1,3}\b").unwrap());
static NON_NUMBER_NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[\p{L}\s[:punct:]]+$").unwrap());
// shortcut: MediaDetection.grepImdbId / parseDate weren't read; these are the usual tt1234567 and yyyy-mm-dd forms.
static IMDB_ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\btt\d{7,8}\b").unwrap());
static DATE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(?:19|20)\d{2}[-.](?:0[1-9]|1[0-2])[-.](?:0[1-9]|[12]\d|3[01])\b").unwrap());

/// How many different number groups the video files in a folder have (commonNumberPattern counts these).
pub fn folder_number_groups(dir: &std::path::Path) -> usize {
    let mut groups: Vec<Vec<String>> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            let video = p.extension().and_then(|x| x.to_str()).is_some_and(|x| VIDEO_EXT.contains(&x.to_lowercase().as_str()));
            let stem = p.file_stem()?.to_string_lossy().to_string();
            let nums: Vec<String> = EPISODE_NUMBERS.find_iter(&stem).map(|m| m.as_str().to_string()).collect();
            (video && !nums.is_empty()).then_some(nums)
        })
        .collect();
    groups.sort();
    groups.dedup();
    groups.len()
}

pub const VIDEO_EXT: &[&str] = &["mkv", "mp4", "avi", "m4v", "mov", "wmv", "mpg", "mpeg", "ts", "webm"];

/// Episode or movie, the way FileBot's Autodetect scores it: folder names first, then rules that add
/// (series, movie) points in order; the first time one side reaches +1 while the other is at -1 wins.
/// shortcut: only the rules that need no online lookup are used (the movie-name rules need TheMovieDB first).
pub fn auto_kind(path: &std::path::Path, number_groups: usize) -> Kind {
    let folders: Vec<String> = path.ancestors().skip(1).take(2).filter_map(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()).collect();
    if folders.iter().any(|f| SERIES_FOLDER.is_match(f)) {
        return Kind::Episode;
    }
    if folders.iter().any(|f| MOVIE_FOLDER.is_match(f)) {
        return Kind::Movie;
    }
    let stem = path.file_stem().unwrap_or_default().to_string_lossy().to_string();
    let padded = format!(" {stem} ");
    let has_year = AD_YEAR.find_iter(&padded).any(|m| m.as_str()[1..5].parse::<u32>().is_ok_and(|y| y >= 1950));
    let episode_numbers = parse_episode(&stem).is_some() || DATE.is_match(&stem);
    // (series, movie, test) in AutoDetection$Rules.apply order.
    let rules = [
        (-1, 0, has_year),                // containsMovieYear
        (5, -1, episode_numbers),         // containsEpisodeNumbers
        (5, -1, number_groups >= 10),     // commonNumberPattern
        (-1, 1, IMDB_ID.is_match(&stem)), // hasImdbId
        (-1, 1, NON_NUMBER_NAME.is_match(&stem)), // nonNumberName
    ];
    let (mut s, mut m) = (0, 0);
    for (ds, dm, hit) in rules {
        if !hit {
            continue;
        }
        s += ds;
        m += dm;
        if s >= 1 && m <= -1 {
            return Kind::Episode;
        }
        if m >= 1 && s <= -1 {
            return Kind::Movie;
        }
    }
    // Undecided: FileBot keeps both candidates; without lookups, an episode number decides.
    if episode_numbers { Kind::Episode } else { Kind::Movie }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn autodetect() {
        let k = |p: &str| auto_kind(std::path::Path::new(p), 0);
        assert_eq!(k("D:/Downloads/Breaking.Bad.S01E01.720p.mkv"), Kind::Episode);
        assert_eq!(k("D:/Downloads/Avatar.2009.1080p.mkv"), Kind::Movie);
        assert_eq!(k("D:/Downloads/Heat.mkv"), Kind::Movie);
        assert_eq!(k("D:/TV Shows/Lost/Pilot.mkv"), Kind::Episode);
        assert_eq!(k("D:/Movies/Thing 2.mkv"), Kind::Movie);
        assert_eq!(k("D:/Downloads/Late.Show.2024.03.15.mkv"), Kind::Episode);
        assert_eq!(auto_kind(std::path::Path::new("D:/x/Show 07.mkv"), 12), Kind::Episode);
    }

    #[test]
    fn episodes() {
        assert_eq!(parse_episode("Breaking.Bad.S02E05.720p.HDTV"), Some(("Breaking Bad".into(), 2, 5)));
        assert_eq!(parse_episode("The Office - 3x14 - Ben Franklin"), Some(("The Office".into(), 3, 14)));
        assert_eq!(parse_episode("[grp] Show_Name_Season 1 Episode 7"), Some(("Show Name".into(), 1, 7)));
        assert_eq!(parse_episode("Avatar.2009.1080p"), None);
        assert_eq!(parse_episode("Doctor.Who.2.05.Rise"), Some(("Doctor Who".into(), 2, 5)));
        assert_eq!(parse_episode("News.2010.05.Report"), None);
    }

    #[test]
    fn movies() {
        assert_eq!(parse_movie("Avatar.2009.1080p.BluRay.x264"), ("Avatar".into(), Some(2009)));
        assert_eq!(parse_movie("Blade Runner 2049 (2017)"), ("Blade Runner 2049".into(), Some(2017)));
        assert_eq!(parse_movie("Heat.1080p.WEB-DL"), ("Heat".into(), None));
        assert_eq!(split_name_year("Avatar 2009"), ("Avatar".into(), Some(2009)));
    }

    #[test]
    fn formats() {
        let v = HashMap::from([("n", "Star Wars: Andor".to_string()), ("y", "2022".to_string()), ("s", "1".to_string())]);
        assert_eq!(format(MOVIE_FORMAT, &v), "Star Wars - Andor (2022)");
        assert_eq!(format("{n.space('.').lower()}{' CD'+pi}", &v), "star.wars:.andor");
        assert_eq!(format("{'Season '+s}/{s.pad(2)}", &v), "Season 1/01");
        assert_eq!(clean_path("Who? Me: Yes. / Part 1..."), "Who Me Yes/Part 1");
    }
}
