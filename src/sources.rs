// Online lookups: TVmaze (no key), TheMovieDB API v3 and TheTVDB API v4 (the person's own keys).
use serde_json::Value;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Source {
    TvMaze,
    TmdbTv,
    Tvdb,
    TmdbMovies,
}

impl Source {
    pub const ALL: [Source; 4] = [Source::TvMaze, Source::TmdbTv, Source::Tvdb, Source::TmdbMovies];
    pub fn label(self) -> &'static str {
        match self {
            Source::TvMaze => "TVmaze",
            Source::TmdbTv => "TheMovieDB",
            Source::Tvdb => "TheTVDB",
            Source::TmdbMovies => "TheMovieDB",
        }
    }
    pub fn is_movie(self) -> bool {
        self == Source::TmdbMovies
    }
    /// The provider ids Media Renamer 1 stores in config.json (tv_providers / movie_providers).
    pub fn id(self) -> &'static str {
        match self {
            Source::TvMaze => "tvmaze",
            Source::TmdbTv | Source::TmdbMovies => "tmdb",
            Source::Tvdb => "tvdb",
        }
    }
    pub fn tv_from_id(id: &str) -> Option<Source> {
        match id {
            "tvmaze" => Some(Source::TvMaze),
            "tmdb" => Some(Source::TmdbTv),
            "tvdb" => Some(Source::Tvdb),
            _ => None,
        }
    }
}

/// Keys and options every lookup needs (copied from the settings for each background job).
#[derive(Clone, Default)]
pub struct Api {
    pub tmdb_key: String,
    pub tvdb_key: String,
    pub tvdb_pin: String,
    pub language: String,
    pub cache_dir: Option<PathBuf>,
    pub cache_days: u64,
}

#[derive(Clone, Debug)]
pub struct Episode {
    pub series: String,
    pub season: u32,
    pub number: u32,
    pub title: String,
    pub airdate: String,
    pub year: String,
}

#[derive(Clone, Debug)]
pub struct Movie {
    pub title: String,
    pub year: String,
    pub traits: Traits,
}

/// What a show or movie is, as far as the databases say: used to pick its library folder.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Traits {
    pub animated: bool,
    pub anime: bool,
    pub documentary: bool,
}

impl Traits {
    /// TheMovieDB: genre 16 = Animation, 99 = Documentary; Japanese animation counts as anime.
    fn from_tmdb(v: &Value) -> Traits {
        let genres: Vec<u64> = v["genre_ids"].as_array().into_iter().flatten().filter_map(Value::as_u64).collect();
        let animated = genres.contains(&16);
        let japanese = v["original_language"].as_str() == Some("ja") || v["origin_country"].as_array().is_some_and(|a| a.iter().any(|c| c == "JP"));
        Traits { animated, anime: animated && japanese, documentary: genres.contains(&99) }
    }

    /// TVmaze: type "Animation" / "Documentary", genre "Anime".
    fn from_tvmaze(show: &Value) -> Traits {
        let kind = show["type"].as_str().unwrap_or_default();
        let genres: Vec<&str> = show["genres"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        let anime = genres.contains(&"Anime") || (kind == "Animation" && show["language"].as_str() == Some("Japanese"));
        Traits { animated: kind == "Animation" || anime, anime, documentary: kind == "Documentary" }
    }

    /// TheTVDB search results: a "genres" list of names, when it is there.
    fn from_tvdb(show: &Value) -> Traits {
        let genres: Vec<String> = show["genres"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_lowercase).collect();
        let animated = genres.iter().any(|g| g == "animation" || g == "anime");
        let japanese = matches!(show["primary_language"].as_str(), Some("jpn")) || show["country"].as_str() == Some("jpn");
        Traits { animated, anime: genres.iter().any(|g| g == "anime") || (animated && japanese), documentary: genres.iter().any(|g| g == "documentary") }
    }
}

const TVMAZE: &str = "https://api.tvmaze.com";
const TMDB: &str = "https://api.themoviedb.org/3";
const TVDB: &str = "https://api4.thetvdb.com/v4";
const AGENT: &str = "MediaRenamer/2.0";

fn cache_file(api: &Api, url: &str, query: &[(&str, &str)]) -> Option<PathBuf> {
    use std::hash::{Hash, Hasher};
    let dir = api.cache_dir.as_ref().filter(|_| api.cache_days > 0)?;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (url, query).hash(&mut h);
    Some(dir.join(format!("{:016x}.json", h.finish())))
}

/// GET JSON, answered from the disk cache while it is younger than `cache_days` (Media Renamer's cache_days).
fn get(api: &Api, url: &str, query: &[(&str, &str)], bearer: Option<&str>) -> Result<Value, String> {
    let cached = cache_file(api, url, query);
    if let Some(f) = &cached {
        let fresh = std::fs::metadata(f)
            .and_then(|m| m.modified())
            .is_ok_and(|t| SystemTime::now().duration_since(t).unwrap_or_default() < Duration::from_secs(api.cache_days * 86_400));
        if fresh {
            if let Ok(v) = std::fs::read_to_string(f).map_err(|e| e.to_string()).and_then(|t| serde_json::from_str(&t).map_err(|e| e.to_string())) {
                return Ok(v);
            }
        }
    }
    let mut req = ureq::get(url).header("User-Agent", AGENT);
    for (k, v) in query {
        req = req.query(*k, *v);
    }
    if let Some(token) = bearer {
        req = req.header("Authorization", &format!("Bearer {token}"));
    }
    let mut resp = req.call().map_err(|e| format!("{url}: {e}"))?;
    let text = resp.body_mut().read_to_string().map_err(|e| e.to_string())?;
    let v: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    // An empty search isn't kept: otherwise a show that was missing once stays "not found" for days.
    let empty = |x: &Value| x.as_array().is_some_and(|a| a.is_empty());
    let nothing = empty(&v) || empty(&v["data"]) || empty(&v["results"]);
    if let Some(f) = cached.filter(|_| !nothing) {
        let _ = f.parent().map(std::fs::create_dir_all);
        let _ = std::fs::write(f, &text);
    }
    Ok(v)
}

fn str_of(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or_default().to_string()
}

fn year_of(date: &str) -> String {
    date.get(..4).unwrap_or_default().to_string()
}

/// How alike two titles are, 0..1 (Dice coefficient of letter pairs after normalising).
/// Pick the search result that fits best, not just the first one: the closest of each result's names
/// (title, English title, aliases) to the name from the file, with a nudge for the right year.
/// Looks at the first 10 results; on a tie the search's own order wins.
fn best_result<'a>(results: &'a [Value], name: &str, year: Option<u32>, names: impl Fn(&Value) -> Vec<String>, year_of: impl Fn(&Value) -> Option<u32>) -> Option<(&'a Value, f32)> {
    let mut best: Option<(&Value, f32, f32)> = None;
    for r in results.iter().take(10) {
        let sim = names(r).iter().map(|n| similarity(name, n)).fold(0.0f32, f32::max);
        let bonus = match (year, year_of(r)) {
            (Some(a), Some(b)) if a == b => 0.15,
            (Some(a), Some(b)) if a.abs_diff(b) <= 1 => 0.05,
            (Some(_), Some(_)) => -0.1,
            _ => 0.0,
        };
        let score = sim + bonus;
        if best.is_none_or(|(_, s, _)| score > s) {
            best = Some((r, score, sim));
        }
    }
    best.map(|(r, _, sim)| (r, sim))
}

fn year_num(s: &str) -> Option<u32> {
    s.get(..4).and_then(|y| y.parse().ok())
}

/// Media Renamer's two-letter language → TheTVDB's three-letter one.
fn tvdb_lang(code: &str) -> &'static str {
    match code {
        "de" => "deu",
        "fr" => "fra",
        "es" => "spa",
        "it" => "ita",
        "nl" => "nld",
        "pt" => "por",
        "sv" => "swe",
        "ja" => "jpn",
        _ => "eng",
    }
}

pub fn similarity(a: &str, b: &str) -> f32 {
    let norm = |s: &str| -> Vec<char> {
        let s: String = s.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
        s.split_whitespace().collect::<Vec<_>>().join(" ").chars().collect()
    };
    let (a, b) = (norm(a), norm(b));
    if a == b {
        return 1.0;
    }
    if a.len() < 2 || b.len() < 2 {
        return 0.0;
    }
    let pairs = |v: &[char]| v.windows(2).map(|w| (w[0], w[1])).collect::<Vec<_>>();
    let (pa, mut pb) = (pairs(&a), pairs(&b));
    let total = (pa.len() + pb.len()) as f32;
    let mut hits = 0;
    for p in pa {
        if let Some(i) = pb.iter().position(|q| *q == p) {
            pb.swap_remove(i);
            hits += 1;
        }
    }
    2.0 * hits as f32 / total
}

/// A show found for a name: its episodes and how sure the match is.
pub struct ShowMatch {
    pub episodes: Vec<Episode>,
    pub confidence: f32,
    pub source: Source,
    pub traits: Traits,
}

// ---- TVmaze -------------------------------------------------------------

fn tvmaze_episodes(api: &Api, name: &str) -> Result<ShowMatch, String> {
    let (query, want_year) = crate::names::split_name_year(name);
    let list = get(api, &format!("{TVMAZE}/search/shows"), &[("q", query.as_str())], None)?;
    let results: Vec<Value> = list.as_array().into_iter().flatten().map(|r| r["show"].clone()).collect();
    let (show, conf) = best_result(&results, &query, want_year, |r| vec![str_of(r, "name")], |r| year_num(&str_of(r, "premiered")))
        .ok_or(format!("TVmaze: no show found for \"{query}\""))?;
    let (id, series, year) = (show["id"].as_u64().unwrap_or(0), str_of(show, "name"), year_of(&str_of(show, "premiered")));
    let list = get(api, &format!("{TVMAZE}/shows/{id}/episodes"), &[], None)?;
    let episodes = list
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|e| {
            Some(Episode {
                series: series.clone(),
                season: e["season"].as_u64()? as u32,
                number: e["number"].as_u64()? as u32,
                title: str_of(e, "name"),
                airdate: str_of(e, "airdate"),
                year: year.clone(),
            })
        })
        .collect();
    Ok(ShowMatch { confidence: conf, episodes, source: Source::TvMaze, traits: Traits::from_tvmaze(show) })
}

// ---- TheMovieDB -----------------------------------------------------------

static TMDB_LAST: Mutex<Option<Instant>> = Mutex::new(None);

/// TMDbClient keeps to 35 requests per 10 seconds; space requests evenly to match.
fn tmdb(api: &Api, path: &str, query: &[(&str, &str)]) -> Result<Value, String> {
    let key = api.tmdb_key.trim();
    if key.is_empty() {
        return Err("TheMovieDB needs your own free API key: add it in Preferences → Databases.".into());
    }
    {
        let mut last = TMDB_LAST.lock().unwrap();
        let gap = Duration::from_millis(10_000 / 35);
        if let Some(t) = *last {
            if t.elapsed() < gap {
                std::thread::sleep(gap - t.elapsed());
            }
        }
        *last = Some(Instant::now());
    }
    let mut q = query.to_vec();
    let lang = if api.language.is_empty() { "en" } else { api.language.as_str() };
    q.push(("language", lang));
    // A v4 read-access token is a long JWT ("eyJ..."); a classic v3 key is 32 hex characters.
    if key.starts_with("eyJ") {
        get(api, &format!("{TMDB}/{path}"), &q, Some(key))
    } else {
        q.push(("api_key", key));
        get(api, &format!("{TMDB}/{path}"), &q, None)
    }
}

/// TMDbClient.searchMovie: a query under 3 characters is only sent when it has a year.
fn too_short(title: &str, year: Option<u32>) -> bool {
    title.chars().count() < 3 && (title.is_empty() || year.is_none())
}

/// lambda$searchMovie$0 drops results without a release date; title falls back to original_title.
fn movie_of(m: &Value) -> Option<Movie> {
    let year = year_of(&str_of(m, "release_date"));
    let title = Some(str_of(m, "title")).filter(|t| !t.is_empty()).unwrap_or_else(|| str_of(m, "original_title"));
    (!year.is_empty()).then_some(Movie { title, year, traits: Traits::from_tmdb(m) })
}

/// The best movie and how sure the match is.
pub fn tmdb_movie(api: &Api, title: &str, year: Option<u32>) -> Result<(Movie, f32), String> {
    if too_short(title, year) {
        return Err(format!("\"{title}\" is too short to search for"));
    }
    let y = year.map(|y| y.to_string()).unwrap_or_default();
    let mut q = vec![("query", title)];
    if year.is_some() {
        q.push(("year", y.as_str()));
    }
    let res = tmdb(api, "search/movie", &q)?;
    let m = res["results"].as_array().into_iter().flatten().find_map(movie_of).ok_or(format!("No movie found for \"{title}\""))?;
    let year_ok = year.is_none_or(|y| m.year == y.to_string());
    let conf = similarity(title, &m.title) * if year_ok { 1.0 } else { 0.8 };
    Ok((m, conf))
}

pub fn tmdb_movies(api: &Api, query: &str) -> Result<Vec<Movie>, String> {
    let (title, year) = crate::names::split_name_year(query);
    if too_short(&title, year) {
        return Ok(vec![]);
    }
    let y = year.map(|y| y.to_string()).unwrap_or_default();
    let mut q = vec![("query", title.as_str())];
    if year.is_some() {
        q.push(("year", y.as_str()));
    }
    let res = tmdb(api, "search/movie", &q)?;
    Ok(res["results"].as_array().into_iter().flatten().filter_map(movie_of).collect())
}

fn tmdb_tv_episodes(api: &Api, name: &str) -> Result<ShowMatch, String> {
    let (query, want_year) = crate::names::split_name_year(name);
    let res = tmdb(api, "search/tv", &[("query", query.as_str())])?;
    let results = res["results"].as_array().cloned().unwrap_or_default();
    let (show, conf) = best_result(&results, &query, want_year, |r| vec![str_of(r, "name"), str_of(r, "original_name")], |r| year_num(&str_of(r, "first_air_date")))
        .ok_or(format!("TheMovieDB: no show found for \"{query}\""))?;
    let id = show["id"].as_u64().unwrap_or(0);
    let series = str_of(show, "name");
    let year = year_of(&str_of(show, "first_air_date"));
    let info = tmdb(api, &format!("tv/{id}"), &[])?;
    let mut out = vec![];
    for s in info["seasons"].as_array().into_iter().flatten() {
        let n = s["season_number"].as_u64().unwrap_or(0);
        let season = tmdb(api, &format!("tv/{id}/season/{n}"), &[])?;
        for e in season["episodes"].as_array().into_iter().flatten() {
            out.push(Episode {
                series: series.clone(),
                season: n as u32,
                number: e["episode_number"].as_u64().unwrap_or(0) as u32,
                title: str_of(e, "name"),
                airdate: str_of(e, "air_date"),
                year: year.clone(),
            });
        }
    }
    Ok(ShowMatch { confidence: conf, episodes: out, source: Source::TmdbTv, traits: Traits::from_tmdb(show) })
}

// ---- TheTVDB v4 ------------------------------------------------------------

static TVDB_TOKEN: Mutex<Option<(String, String)>> = Mutex::new(None);

/// Log in once per key (POST /login with apikey and optional subscriber pin) and keep the token.
/// Keys and PINs pasted from a web page can carry spaces, quotes or invisible characters.
fn clean_secret(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_graphic() && *c != '"' && *c != '\'').collect()
}

/// One login attempt: the token, or TheTVDB's own reason for refusing.
fn tvdb_login(key: &str, pin: Option<&str>) -> Result<String, (u16, String)> {
    let mut body = serde_json::json!({ "apikey": key });
    if let Some(pin) = pin {
        body["pin"] = Value::String(pin.to_string());
    }
    let mut resp = ureq::post(&format!("{TVDB}/login"))
        .config()
        .http_status_as_error(false)
        .build()
        .header("User-Agent", AGENT)
        .header("Content-Type", "application/json")
        .send(body.to_string())
        .map_err(|e| (0, format!("couldn't reach TheTVDB ({e})")))?;
    let status = resp.status().as_u16();
    let text = resp.body_mut().read_to_string().unwrap_or_default();
    let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    if let Some(t) = v["data"]["token"].as_str().filter(|_| status == 200) {
        return Ok(t.to_string());
    }
    let msg = v["message"].as_str().or(v["status"].as_str()).map(String::from).unwrap_or_else(|| text.chars().take(200).collect());
    Err((status, msg))
}

fn tvdb_token(api: &Api) -> Result<String, String> {
    let key = clean_secret(&api.tvdb_key);
    let pin = clean_secret(&api.tvdb_pin);
    if key.is_empty() {
        return Err("TheTVDB needs your own API key: add it in Preferences → Databases.".into());
    }
    if let Some((k, t)) = TVDB_TOKEN.lock().unwrap().clone() {
        if k == key {
            return Ok(t);
        }
    }
    // Project keys must be sent without a PIN and user keys with one: if a login with a PIN is refused,
    // try once without it before giving up.
    let first = tvdb_login(&key, (!pin.is_empty()).then_some(pin.as_str()));
    let result = match first {
        Err((400 | 401, _)) if !pin.is_empty() => tvdb_login(&key, None).or(first),
        other => other,
    };
    match result {
        Ok(token) => {
            *TVDB_TOKEN.lock().unwrap() = Some((key, token.clone()));
            Ok(token)
        }
        Err((0, msg)) => Err(format!("TheTVDB login: {msg}")),
        Err((status, msg)) => {
            let hint = if pin.is_empty() {
                "Check the API key in Preferences → Databases (it must be a v4 key from thetvdb.com/dashboard/account/apikey; if it's a user-supported key it also needs your subscriber PIN)."
            } else {
                "Check the API key and PIN in Preferences → Databases (a v4 key from thetvdb.com/dashboard/account/apikey; the PIN is only for user-supported keys)."
            };
            Err(format!("TheTVDB refused the login ({status}: {msg}). {hint}"))
        }
    }
}

fn tvdb_episodes(api: &Api, name: &str) -> Result<ShowMatch, String> {
    let token = tvdb_token(api)?;
    let (query, want_year) = crate::names::split_name_year(name);
    let lang = tvdb_lang(&api.language);
    let res = get(api, &format!("{TVDB}/search"), &[("query", query.as_str()), ("type", "series")], Some(&token))?;
    let results = res["data"].as_array().cloned().unwrap_or_default();
    // TheTVDB often keeps a show under its original-language name ("進撃の巨人"), with the English
    // name in "translations" and other names in "aliases": all of them count.
    let names = |r: &Value| -> Vec<String> {
        let mut v = vec![str_of(r, "name")];
        if let Some(t) = r["translations"].as_object() {
            v.extend(t.values().filter_map(Value::as_str).map(String::from));
        }
        v.extend(r["aliases"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from));
        v
    };
    let (show, conf) = best_result(&results, &query, want_year, names, |r| year_num(&str_of(r, "year")))
        .ok_or(format!("TheTVDB: no show found for \"{query}\""))?;
    let id = show["tvdb_id"].as_str().map(str::to_string).or_else(|| show["tvdb_id"].as_u64().map(|n| n.to_string())).unwrap_or_default();
    // The show's name in the chosen language when TheTVDB has it.
    let series = show["translations"][lang].as_str().map(String::from).filter(|n| !n.is_empty()).unwrap_or_else(|| str_of(show, "name"));
    let year = str_of(show, "year");
    let mut out = vec![];
    // Episode titles in the chosen language; if TheTVDB has no translation, the plain list.
    let mut base = format!("{TVDB}/series/{id}/episodes/default/{lang}");
    // shortcut: at most 20 pages of 500 episodes; plenty for any show.
    for page in 0..20 {
        let p = page.to_string();
        let translated = base.ends_with(lang);
        let v = match get(api, &base, &[("page", p.as_str())], Some(&token)) {
            Ok(v) if !(page == 0 && translated && v["data"]["episodes"].as_array().is_none_or(|a| a.is_empty())) => v,
            Err(e) if !(page == 0 && translated) => return Err(e),
            _ => {
                base = format!("{TVDB}/series/{id}/episodes/default");
                get(api, &base, &[("page", p.as_str())], Some(&token))?
            }
        };
        for e in v["data"]["episodes"].as_array().into_iter().flatten() {
            out.push(Episode {
                series: series.clone(),
                season: e["seasonNumber"].as_u64().unwrap_or(0) as u32,
                number: e["number"].as_u64().unwrap_or(0) as u32,
                title: str_of(e, "name"),
                airdate: str_of(e, "aired"),
                year: year.clone(),
            });
        }
        if v["links"]["next"].is_null() {
            break;
        }
    }
    if out.is_empty() {
        return Err(format!("TheTVDB found \"{series}\" but it has no episodes listed"));
    }
    Ok(ShowMatch { confidence: conf, episodes: out, source: Source::Tvdb, traits: Traits::from_tvdb(show) })
}

pub fn episodes(api: &Api, src: Source, name: &str) -> Result<ShowMatch, String> {
    match src {
        Source::TvMaze => tvmaze_episodes(api, name),
        Source::Tvdb => tvdb_episodes(api, name),
        _ => tmdb_tv_episodes(api, name),
    }
}

/// Media Renamer's "TV lookup order (first confident match wins)": try each provider in order and stop
/// at the first one at or above the threshold; otherwise keep the most confident answer.
/// Try the TV sources in order. A source wins when it is confident about the show AND has the
/// episodes the files need; otherwise the next one is asked (TVmaze may know the show but number it
/// differently, or not have the latest season). If none has everything, the one with the most of
/// the wanted episodes is used, then the most confident.
pub fn episodes_in_order(api: &Api, order: &[Source], name: &str, threshold: f32, wanted: &[(u32, u32)]) -> Result<ShowMatch, String> {
    let mut best: Option<(usize, ShowMatch)> = None;
    let mut errors = vec![];
    for &src in order {
        match episodes(api, src, name) {
            Ok(m) => {
                let have = wanted.iter().filter(|(s, e)| m.episodes.iter().any(|x| x.season == *s && x.number == *e)).count();
                if m.confidence >= threshold && have == wanted.len() {
                    return Ok(m);
                }
                if best.as_ref().is_none_or(|(h, b)| (have, m.confidence) > (*h, b.confidence)) {
                    best = Some((have, m));
                }
            }
            Err(e) => errors.push(e),
        }
    }
    best.map(|(_, m)| m).ok_or_else(|| errors.join(" · "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tmdb_rules() {
        assert!(too_short("Up", None));
        assert!(!too_short("Up", Some(2009)));
        assert!(!too_short("Heat", None));
        let undated = serde_json::json!({"title": "X", "release_date": ""});
        assert!(movie_of(&undated).is_none());
        let m = movie_of(&serde_json::json!({"title": "", "original_title": "Amélie", "release_date": "2001-04-25"})).unwrap();
        assert_eq!((m.title.as_str(), m.year.as_str()), ("Amélie", "2001"));
    }

    #[test]
    fn picks_best_result() {
        use serde_json::json;
        let tvdb_names = |r: &Value| -> Vec<String> {
            let mut v = vec![str_of(r, "name")];
            v.extend(r["translations"].as_object().into_iter().flat_map(|t| t.values()).filter_map(Value::as_str).map(String::from));
            v.extend(r["aliases"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from));
            v
        };
        let y = |r: &Value| year_num(&str_of(r, "year"));
        // The right show is second and only matches through its English translation.
        let res = vec![
            json!({"name": "Attack on Titan: Junior High", "year": "2015", "translations": {"eng": "Attack on Titan: Junior High"}}),
            json!({"name": "進撃の巨人", "year": "2013", "translations": {"eng": "Attack on Titan", "jpn": "進撃の巨人"}, "aliases": ["Shingeki no Kyojin"]}),
        ];
        let (r, conf) = best_result(&res, "Attack on Titan", None, tvdb_names, y).unwrap();
        assert_eq!(str_of(r, "year"), "2013");
        assert_eq!(conf, 1.0);
        let (r, _) = best_result(&res, "Shingeki no Kyojin", None, tvdb_names, y).unwrap();
        assert_eq!(str_of(r, "year"), "2013");
        // The year from the file picks between remakes.
        let res = vec![json!({"name": "Doctor Who", "year": "1963"}), json!({"name": "Doctor Who", "year": "2005"}), json!({"name": "Doctor Who", "year": "2023"})];
        let (q, yr) = crate::names::split_name_year("Doctor Who 2005");
        let (r, _) = best_result(&res, &q, yr, tvdb_names, y).unwrap();
        assert_eq!(str_of(r, "year"), "2005");
        assert_eq!(tvdb_lang("en"), "eng");
        assert!(best_result(&[], "x", None, tvdb_names, y).is_none());
    }

    #[test]
    fn secrets_are_cleaned() {
        assert_eq!(clean_secret(" \"ab-12\u{200b}cd\" \n"), "ab-12cd");
    }

    #[test]
    fn traits() {
        let anime = Traits::from_tvmaze(&serde_json::json!({"type": "Animation", "genres": ["Anime", "Action"], "language": "Japanese"}));
        assert!(anime.animated && anime.anime);
        let cartoon = Traits::from_tvmaze(&serde_json::json!({"type": "Animation", "genres": ["Comedy"], "language": "English"}));
        assert!(cartoon.animated && !cartoon.anime);
        assert_eq!(Traits::from_tvmaze(&serde_json::json!({"type": "Scripted", "genres": ["Drama"]})), Traits::default());
        let m = Traits::from_tmdb(&serde_json::json!({"genre_ids": [16, 10751], "original_language": "en"}));
        assert!(m.animated && !m.anime);
        let ghibli = Traits::from_tmdb(&serde_json::json!({"genre_ids": [16, 14], "original_language": "ja"}));
        assert!(ghibli.anime);
        assert!(Traits::from_tmdb(&serde_json::json!({"genre_ids": [99]})).documentary);
    }

    #[test]
    fn similar() {
        assert_eq!(similarity("Breaking Bad", "breaking.bad"), 1.0);
        assert!(similarity("The Office US", "The Office") > 0.8);
        assert!(similarity("Lost", "Lost Girl") < 0.85);
    }
}
