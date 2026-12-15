#![windows_subsystem = "windows"]
mod config;
mod icons;
mod library;
mod names;
mod net;
mod setup;
mod sources;
mod theme;
mod transfer;
mod update;

use config::{Batch, Config, Op, Preset};
use eframe::egui::{self, pos2, vec2, Color32, FontId, Id, Rect, Sense, Stroke, StrokeKind, UiBuilder};
use icons::Icon;
use library::{NewShow, ShowChoice};
use names::Kind;
use sources::{Api, Episode, Movie, Source};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};
use theme::Palette;

const APP_NAME: &str = "Media Renamer 2.0";
/// Only videos go in the list.
const MEDIA_EXT: &[&str] = &["mkv", "mp4", "avi", "m4v", "mov", "wmv", "mpg", "mpeg", "ts", "m2ts", "webm", "flv"];
// RenameList.<init>: list.setFixedCellHeight(28).
const ROW_H: f32 = 28.0;
const ICON_ICO: &[u8] = include_bytes!("../assets/icon.ico");
const LANGUAGES: [(&str, &str); 9] =
    [("en", "English"), ("de", "German"), ("fr", "French"), ("es", "Spanish"), ("it", "Italian"), ("nl", "Dutch"), ("pt", "Portuguese"), ("sv", "Swedish"), ("ja", "Japanese")];

#[derive(PartialEq, Clone, Copy)]
enum Panel {
    Rename,
    Episodes,
    Preferences,
}

/// What the Match menu ran: one data source, or Smart Mode's Autodetect.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode {
    Lookup(Source),
    Auto,
}

impl Mode {
    /// Media Renamer 1's source ids.
    fn id(self) -> &'static str {
        match self {
            Mode::Auto => "auto",
            Mode::Lookup(Source::TvMaze) => "tvmaze",
            Mode::Lookup(Source::TmdbTv) => "tmdb_tv",
            Mode::Lookup(Source::Tvdb) => "tvdb",
            Mode::Lookup(Source::TmdbMovies) => "tmdb_movie",
        }
    }
    fn from_id(id: &str) -> Mode {
        match id {
            "tvmaze" => Mode::Lookup(Source::TvMaze),
            "tmdb_tv" => Mode::Lookup(Source::TmdbTv),
            "tvdb" => Mode::Lookup(Source::Tvdb),
            "tmdb_movie" => Mode::Lookup(Source::TmdbMovies),
            _ => Mode::Auto,
        }
    }
    fn label(self) -> &'static str {
        match self {
            Mode::Auto => "Autodetect",
            Mode::Lookup(Source::TmdbMovies) => "TheMovieDB (movies)",
            Mode::Lookup(s) => s.label(),
        }
    }
}

#[derive(Clone, Debug)]
struct NewName {
    text: String,
    /// Below the auto-accept threshold: shown in amber and skipped until accepted.
    review: bool,
    conf: f32,
    /// What the lookup found (movie or show, animated ...), for sorting into the library.
    lib: Option<library::Info>,
}

struct Item {
    file: PathBuf,
    name: Option<NewName>,
}

struct SearchTab {
    title: String,
    source: Source,
    episodes: Vec<Episode>,
    movies: Vec<Movie>,
    millis: u128,
}

enum Msg {
    Names(Vec<PathBuf>, Vec<Option<NewName>>, String),
    Search(Result<SearchTab, String>),
    Progress(String),
    Renamed(Done),
    /// The update check's answer; true when "Check for updates now" asked.
    UpdateChecked(Result<update::Check, String>, bool),
    /// Update download: bytes so far, size.
    UpdateProgress(u64, u64),
    UpdateDone(Result<update::Installed, String>),
}

/// Everything about updating Media Renamer itself.
#[derive(Default)]
struct Updates {
    /// When the automatic check at start is due (None: done, off, or a screenshot run).
    due: Option<Instant>,
    checking: bool,
    /// A newer release that can be installed.
    available: Option<update::Release>,
    /// The last check's result, for Preferences › Updates.
    note: String,
    /// The update window is open.
    open: bool,
    /// Downloading: (bytes so far, size).
    downloading: Option<(u64, u64)>,
    cancel: Arc<AtomicBool>,
    /// Why the last attempt failed, shown in the update window.
    error: Option<String>,
    /// The new version was saved rather than installed: what to do with it, and where it is.
    saved: Option<(String, PathBuf)>,
}

/// One file to rename / move / copy.
struct Job {
    from: PathBuf,
    to: PathBuf,
    title: String,
}

/// What a background rename did.
struct Done {
    results: Vec<(PathBuf, Result<PathBuf, String>)>,
    ops: Vec<Op>,
    tagged: usize,
    skipped: usize,
    failed: Vec<String>,
}

/// A file in the "Sort into Library" confirmation.
struct PlanRow {
    from: PathBuf,
    title: String,
    file_name: String,
    user_dirs: Vec<String>,
    info: Option<library::Info>,
    category: String,
    include: bool,
    /// Subtitles (and other sidecars) that will go with it.
    subs: usize,
}

struct Plan {
    rows: Vec<PlanRow>,
    choices: HashMap<NewShow, ShowChoice>,
    lister: library::Lister,
    /// Close calls left out until accepted.
    review: usize,
}

struct App {
    cfg: Config,
    pal: Palette,
    panel: Panel,
    items: Vec<Item>,
    selected: Option<usize>,
    status: String,
    busy: bool,
    last_mode: Mode,
    history: Vec<Batch>,
    history_open: bool,
    preset_open: bool,
    preset_name: String,
    preset_source: String,
    query: String,
    list_source: Source,
    season: u32,
    airdate_order: bool,
    tabs: Vec<SearchTab>,
    tab: usize,
    prefs: Config,
    prefs_tab: usize,
    logo: Option<egui::TextureHandle>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    shot: Option<(PathBuf, u32)>,
    plan: Option<Plan>,
    updates: Updates,
}

fn ext_of(f: &Path) -> String {
    f.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default()
}

fn is_video(f: &Path) -> bool {
    f.extension().is_some_and(|e| names::VIDEO_EXT.contains(&e.to_string_lossy().to_lowercase().as_str()))
}

/// The largest image in an .ico file as RGBA (PNG entries, or 32-bit bitmaps like Media Renamer's icon).
fn decode_ico(b: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let count = u16::from_le_bytes([*b.get(4)?, *b.get(5)?]) as usize;
    let mut best: Option<(u32, usize, usize, u32, u32)> = None;
    for i in 0..count {
        let e = b.get(6 + i * 16..22 + i * 16)?;
        let (w, h) = (if e[0] == 0 { 256 } else { e[0] as u32 }, if e[1] == 0 { 256 } else { e[1] as u32 });
        let size = u32::from_le_bytes(e[8..12].try_into().ok()?) as usize;
        let off = u32::from_le_bytes(e[12..16].try_into().ok()?) as usize;
        if best.is_none_or(|(a, ..)| w * h > a) {
            best = Some((w * h, off, size, w, h));
        }
    }
    let (_, off, size, w, h) = best?;
    let data = b.get(off..off + size)?;
    if data.starts_with(b"\x89PNG") {
        let mut dec = png::Decoder::new(std::io::Cursor::new(data));
        dec.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
        let mut reader = dec.read_info().ok()?;
        let mut buf = vec![0; reader.output_buffer_size()?];
        let info = reader.next_frame(&mut buf).ok()?;
        buf.truncate(info.buffer_size());
        let rgba = match info.color_type {
            png::ColorType::Rgba => buf,
            png::ColorType::GrayscaleAlpha => buf.chunks(2).flat_map(|c| [c[0], c[0], c[0], c[1]]).collect(),
            _ => return None,
        };
        return Some((info.width, info.height, rgba));
    }
    if u16::from_le_bytes([*data.get(14)?, *data.get(15)?]) != 32 {
        return None;
    }
    let px = data.get(40..40 + (w * h * 4) as usize)?;
    let mut out = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let s = (((h - 1 - y) * w + x) * 4) as usize;
            let d = ((y * w + x) * 4) as usize;
            out[d..d + 4].copy_from_slice(&[px[s + 2], px[s + 1], px[s], px[s + 3]]);
        }
    }
    Some((w, h, out))
}

impl App {
    fn new(cc: &eframe::CreationContext, shot: Option<PathBuf>, updated_from: Option<String>) -> Self {
        let first_run = !config::home().join("config.json").exists();
        let cfg = Config::load();
        let imported = first_run && cfg != Config::default();
        if imported {
            let _ = cfg.save();
        }
        let pal = theme::palette(&cfg.theme);
        theme::apply(&cc.egui_ctx, &pal);
        let logo = decode_ico(ICON_ICO).map(|(w, h, rgba)| {
            cc.egui_ctx.load_texture("logo", egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba), egui::TextureOptions::LINEAR)
        });
        let (tx, rx) = channel();
        // Screenshot runs stay offline and look the same every time.
        let updates = Updates { due: (cfg.check_updates && shot.is_none()).then(|| Instant::now() + Duration::from_secs(3)), ..Default::default() };
        if shot.is_none() {
            update::clean_up_later();
        }
        Self {
            prefs: cfg.clone(),
            status: if let Some(from) = updated_from.filter(|f| f.as_str() != update::current()) {
                format!("Media Renamer is updated from {from} to {}. Your settings and history are kept.", update::current())
            } else if imported {
                "Settings taken over from Media Renamer. Drop files on Original Files, then press Match.".into()
            } else {
                "Drop files or folders on Original Files, then press Match.".into()
            },
            last_mode: Mode::Auto,
            cfg,
            pal,
            panel: Panel::Rename,
            items: vec![],
            selected: None,
            busy: false,
            history: config::load_history(),
            history_open: false,
            preset_open: false,
            preset_name: String::new(),
            preset_source: "auto".into(),
            query: String::new(),
            list_source: Source::TvMaze,
            season: 0,
            airdate_order: true,
            tabs: vec![],
            tab: 0,
            prefs_tab: 0,
            logo,
            tx,
            rx,
            shot: shot.map(|p| (p, 0)),
            plan: None,
            updates,
        }
    }

    fn save_cfg(&mut self) {
        if let Err(e) = self.cfg.save() {
            self.status = format!("Couldn't save settings: {e}");
        }
    }

    /// Add videos (folders are searched); anything else is left out. Says what was left out.
    fn add_paths(&mut self, paths: &[PathBuf]) {
        let (mut added, mut other) = (0, 0);
        for p in paths {
            self.add(p, &mut added, &mut other);
        }
        if other > 0 {
            self.status = format!("Added {added} video(s). Left out {other} file(s) that aren't videos.");
        } else if added > 0 {
            self.status = format!("Added {added} video(s). Press Match to look them up.");
        }
    }

    fn add(&mut self, p: &Path, added: &mut usize, other: &mut usize) {
        if p.is_dir() {
            let mut entries: Vec<_> = std::fs::read_dir(p).into_iter().flatten().flatten().map(|e| e.path()).collect();
            entries.sort();
            for e in entries {
                // Sample clips are never wanted in the library.
                let sample = e.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("sample"));
                if !sample {
                    self.add(&e, added, other);
                }
            }
        } else if p.extension().and_then(|e| e.to_str()).is_some_and(|e| MEDIA_EXT.contains(&e.to_lowercase().as_str())) {
            let stem = p.file_stem().unwrap_or_default().to_string_lossy().to_lowercase();
            if stem == "sample" || stem.ends_with("-sample") || stem.ends_with(".sample") {
                *other += 1;
            } else if !self.items.iter().any(|i| i.file == p) {
                self.items.push(Item { file: p.to_path_buf(), name: None });
                *added += 1;
            }
        } else {
            *other += 1;
        }
    }

    fn start_match(&mut self, ctx: &egui::Context, mode: Mode) {
        if self.items.is_empty() {
            self.status = "Add some files first (Load, or drag and drop).".into();
            return;
        }
        self.last_mode = mode;
        let files: Vec<PathBuf> = self.items.iter().map(|i| i.file.clone()).collect();
        let (cfg, tx, ctx) = (self.cfg.clone(), self.tx.clone(), ctx.clone());
        self.busy = true;
        self.status = format!("{}: looking up {} file(s)…", mode.label(), files.len());
        std::thread::spawn(move || {
            let (names, status) = match_files(&files, mode, &cfg);
            let _ = tx.send(Msg::Names(files, names, status));
            ctx.request_repaint();
        });
    }

    fn start_search(&mut self, ctx: &egui::Context) {
        let q = self.query.trim().to_string();
        if q.is_empty() || self.busy {
            return;
        }
        let (src, api, tx, ctx) = (self.list_source, self.cfg.api(), self.tx.clone(), ctx.clone());
        self.busy = true;
        self.status = format!("Searching {} for \"{q}\"…", src.label());
        std::thread::spawn(move || {
            let t0 = std::time::Instant::now();
            let res = if src.is_movie() {
                sources::tmdb_movies(&api, &q).map(|movies| SearchTab { title: q.clone(), source: src, episodes: vec![], movies, millis: 0 })
            } else {
                sources::episodes(&api, src, &q).map(|m| SearchTab {
                    title: m.episodes.first().map(|e| e.series.clone()).unwrap_or(q.clone()),
                    source: m.source,
                    episodes: m.episodes,
                    movies: vec![],
                    millis: 0,
                })
            };
            let _ = tx.send(Msg::Search(res.map(|mut t| {
                t.millis = t0.elapsed().as_millis();
                t
            })));
            ctx.request_repaint();
        });
    }

    /// The new name with its extension (unless Rename Options → Extension is Override).
    fn new_file_name(&self, file: &Path, n: &NewName) -> String {
        if self.cfg.extension == "override" { n.text.clone() } else { format!("{}{}", n.text, ext_of(file)) }
    }

    fn rename(&mut self, ctx: &egui::Context) {
        if self.cfg.library_sort {
            self.open_plan();
            return;
        }
        let out_dir = (!self.cfg.output_dir.trim().is_empty()).then(|| PathBuf::from(self.cfg.output_dir.trim()));
        let (mut jobs, mut failed, mut skipped) = (vec![], vec![], 0);
        for item in &self.items {
            let Some(n) = &item.name else { continue };
            if n.review {
                skipped += 1;
                continue;
            }
            let f = item.file.clone();
            let base = out_dir.clone().unwrap_or_else(|| f.parent().unwrap_or(Path::new(".")).to_path_buf());
            let to = base.join(self.new_file_name(&f, n));
            if to == f {
                continue;
            }
            if to.exists() {
                failed.push(format!("{} already exists", to.display()));
                continue;
            }
            jobs.push(Job { from: f, to, title: n.text.clone() });
        }
        self.run_jobs(ctx, jobs, skipped, failed);
    }

    /// Do the file operations on a background thread (copies to a NAS can take minutes), with the
    /// progress, speed and time left in the status bar.
    fn run_jobs(&mut self, ctx: &egui::Context, jobs: Vec<Job>, skipped: usize, failed: Vec<String>) {
        if jobs.is_empty() {
            self.finish_rename(Done { results: vec![], ops: vec![], tagged: 0, skipped, failed });
            return;
        }
        let action = self.cfg.action.clone();
        let (others, meta) = (self.cfg.rename_sidecars, self.cfg.write_metadata);
        let listed: Vec<PathBuf> = self.items.iter().map(|i| i.file.clone()).collect();
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        self.busy = true;
        self.status = format!("{} {} file(s)…", verb(&action), jobs.len());
        std::thread::spawn(move || {
            let count = jobs.len();
            let mut done = Done { results: vec![], ops: vec![], tagged: 0, skipped, failed };
            // Find every video's .nfo / pictures (when that setting is on) before anything moves.
            let subs: Vec<Vec<(PathBuf, String)>> = jobs.iter().map(|j| transfer::sidecars(&j.from, others, &listed)).collect();
            let size = |p: &Path| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
            let all_bytes: u64 = jobs.iter().zip(&subs).map(|(j, s)| size(&j.from) + s.iter().map(|(p, _)| size(p)).sum::<u64>()).sum();
            let started = std::time::Instant::now();
            let mut before = 0u64; // bytes of the files already finished
            let send = |text: String| {
                let _ = tx.send(Msg::Progress(text));
                ctx.request_repaint();
            };
            for (k, (j, subs)) in jobs.into_iter().zip(subs).enumerate() {
                let name = j.to.file_name().unwrap_or_default().to_string_lossy().to_string();
                let head = format!("{} {} of {count}: {name}", verb(&action), k + 1);
                send(format!("{head}…"));
                let mut report = |d: u64, t: u64| {
                    let overall = before + d;
                    let secs = started.elapsed().as_secs_f64().max(0.001);
                    let rate = overall as f64 / secs;
                    let mut line = format!("{head} — {}%", if t > 0 { d * 100 / t } else { 100 });
                    if secs > 1.0 && rate > 0.0 {
                        let left = (all_bytes.saturating_sub(overall)) as f64 / rate;
                        line += &format!(" · {}/s · {} of {}", transfer::size_text(rate as u64), transfer::size_text(overall), transfer::size_text(all_bytes));
                        line += &format!(" · {} left", time_left(left));
                    }
                    send(line);
                };
                // Moving: tag the title while the file is still on this computer (much faster than over the network).
                let moving = matches!(action.as_str(), "move" | "keeplink");
                if meta && moving && write_title(&j.from, &j.title) {
                    done.tagged += 1;
                }
                let res = j.to.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|_| transfer::apply_action(&action, &j.from, &j.to, &mut report));
                match res {
                    Ok(()) => {
                        before += size(&j.to).max(if action == "copy" { 0 } else { size(&j.from) });
                        done.ops.push(Op { src: j.from.display().to_string(), dst: j.to.display().to_string(), action: action.clone() });
                        if meta && action == "copy" && write_title(&j.to, &j.title) {
                            done.tagged += 1;
                        }
                        // .nfo files and pictures follow when that setting is on, named after the new video.
                        let new_stem = j.to.file_stem().unwrap_or_default().to_string_lossy().to_string();
                        let dir = j.to.parent().unwrap_or(Path::new("."));
                        for (sub, suffix) in subs {
                            let dst = dir.join(format!("{new_stem}{suffix}"));
                            let n = size(&sub);
                            if !dst.exists() && transfer::apply_action(&action, &sub, &dst, &mut |_, _| {}).is_ok() {
                                done.ops.push(Op { src: sub.display().to_string(), dst: dst.display().to_string(), action: action.clone() });
                            }
                            before += n;
                        }
                        done.results.push((j.from, Ok(j.to)));
                    }
                    Err(e) => {
                        before += size(&j.from) + subs.iter().map(|(p, _)| size(p)).sum::<u64>();
                        let msg = format!("{}: {e}", j.from.display());
                        done.results.push((j.from, Err(msg)));
                    }
                }
            }
            let _ = tx.send(Msg::Renamed(done));
            ctx.request_repaint();
        });
    }

    fn finish_rename(&mut self, d: Done) {
        let Done { results, ops, tagged, skipped, mut failed } = d;
        let moved = matches!(self.cfg.action.as_str(), "move" | "keeplink");
        let mut n = 0;
        for (from, r) in results {
            match r {
                Ok(to) => {
                    n += 1;
                    if let Some(item) = self.items.iter_mut().find(|i| i.file == from) {
                        if moved {
                            item.file = to;
                        }
                        item.name = None;
                    }
                }
                Err(e) => failed.push(e),
            }
        }
        let done = if self.cfg.action == "move" && !self.cfg.library_sort { "Renamed" } else { past(&self.cfg.action) };
        self.status = format!("{done} {n} file(s). Use Undo to revert.");
        if tagged > 0 {
            self.status += &format!(" Title tags written to {tagged} file(s).");
        }
        if skipped > 0 {
            self.status += &format!(" {skipped} close call(s) skipped: double-click an amber row to accept it.");
        }
        if !failed.is_empty() {
            self.status += &format!(" {} failed: {}", failed.len(), failed.join("; "));
        }
        if !ops.is_empty() {
            let (id, time) = config::now_text();
            self.history.push(Batch { id, time, ops });
            if let Err(e) = config::save_history(&self.history) {
                self.status += &format!(" Couldn't save the rename history (Undo works until you close Media Renamer): {e}");
            }
        }
    }

    /// Sort into Library: work out where every matched file goes and ask before touching anything.
    fn open_plan(&mut self) {
        if !self.cfg.library_ready() {
            self.status = "Set your library folders first (Preferences → Library).".into();
            self.open_prefs(4);
            return;
        }
        let settings = self.cfg.library();
        let listed: Vec<PathBuf> = self.items.iter().map(|i| i.file.clone()).collect();
        let mut rows = vec![];
        let mut review = 0;
        for item in &self.items {
            let Some(n) = &item.name else { continue };
            if n.review {
                review += 1;
                continue;
            }
            let full = self.new_file_name(&item.file, n);
            let mut parts: Vec<String> = full.split('/').map(String::from).collect();
            let file_name = parts.pop().unwrap_or_default();
            let category = n.lib.as_ref().map(|i| library::category_for(i, &settings)).unwrap_or("").to_string();
            let subs = transfer::sidecars(&item.file, self.cfg.rename_sidecars, &listed).len();
            rows.push(PlanRow { from: item.file.clone(), title: n.text.clone(), file_name, user_dirs: parts, info: n.lib.clone(), category, include: true, subs });
        }
        if rows.is_empty() {
            self.status = if review > 0 { "Only close calls are left: double-click an amber row to accept it first.".into() } else { "Nothing to sort: press Match first.".into() };
            return;
        }
        self.plan = Some(Plan { rows, choices: HashMap::new(), lister: library::Lister::default(), review });
    }

    /// The confirmation shown before anything is moved into the library.
    fn plan_window(&mut self, ctx: &egui::Context) {
        let p = self.pal;
        let settings = self.cfg.library();
        let action = self.cfg.action.clone();
        let Some(plan) = self.plan.as_mut() else { return };
        let Plan { rows, choices, lister, review } = plan;
        let dests: Vec<Result<library::Dest, String>> = rows
            .iter()
            .map(|r| match &r.info {
                Some(info) => library::resolve(info, &r.category, &r.file_name, &r.user_dirs, &settings, choices, lister),
                None => Err("Not matched online, so it can't be sorted (names came from a text file)".into()),
            })
            .collect();
        // New TV show folders, with how many of the ticked episodes need each.
        let mut new_shows: std::collections::BTreeMap<NewShow, (usize, String)> = Default::default();
        for (r, d) in rows.iter().zip(&dests) {
            if let (true, Ok(library::Dest { new_show: Some(k), .. })) = (r.include, d) {
                let e = new_shows.entry(k.clone()).or_insert((0, r.category.clone()));
                e.0 += 1;
            }
        }
        let go: Vec<usize> = (0..rows.len()).filter(|&i| rows[i].include && dests[i].as_ref().is_ok_and(|d| !d.skipped)).collect();
        let new_count = new_shows.keys().filter(|k| choices.get(*k).is_none_or(|c| *c == ShowChoice::Create)).count();
        let (mut confirm, mut cancel) = (false, false);

        egui::Modal::new(Id::unique("library-plan")).show(ctx, |ui| {
            let size = ctx.content_rect().size();
            ui.set_width((size.x - 120.0).clamp(520.0, 1100.0));
            ui.heading(format!("{} into your library", verb(&action)));
            ui.label(egui::RichText::new("Nothing has been moved yet. Check where each file will go, then confirm.").color(p.muted));
            ui.add_space(8.0);

            if !new_shows.is_empty() {
                egui::Frame::new().stroke(Stroke::new(1.0, p.amber)).corner_radius(6.0).inner_margin(10.0).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(egui::RichText::new(format!("New folders: {} TV show(s) don't have a folder in your library yet", new_shows.len())).strong().color(p.amber));
                    ui.label("Make a new folder for each, put the episodes in a folder you already have, or leave them out:");
                    ui.add_space(4.0);
                    egui::Grid::new("new-shows").num_columns(3).spacing(vec2(14.0, 6.0)).show(ui, |ui| {
                        for (key, (count, cat)) in &new_shows {
                            ui.label(egui::RichText::new(&key.folder).strong());
                            ui.label(egui::RichText::new(format!("{} · {count} episode(s)", library::label(cat))).color(p.muted));
                            let choice = choices.entry(key.clone()).or_insert(ShowChoice::Create);
                            let text = match choice {
                                ShowChoice::Create => format!("Create new folder \"{}\"", key.folder),
                                ShowChoice::Existing(d) => format!("Put in existing \"{d}\""),
                                ShowChoice::Skip => "Skip these episodes".into(),
                            };
                            let existing = lister.dirs(&key.root).to_vec();
                            egui::ComboBox::from_id_salt(("show-choice", &key.root, &key.folder)).width(320.0).selected_text(text).height(320.0).show_ui(ui, |ui| {
                                ui.selectable_value(choice, ShowChoice::Create, format!("Create new folder \"{}\"", key.folder));
                                ui.selectable_value(choice, ShowChoice::Skip, "Skip these episodes");
                                if !existing.is_empty() {
                                    ui.separator();
                                    ui.label(egui::RichText::new("Put in an existing folder:").color(p.muted));
                                }
                                for d in existing {
                                    ui.selectable_value(choice, ShowChoice::Existing(d.clone()), d);
                                }
                            });
                            ui.end_row();
                        }
                    });
                });
                ui.add_space(8.0);
            }

            let list_h = (size.y - 360.0).max(160.0);
            let total = ui.available_width() - 16.0;
            let file_w = (total * 0.3).clamp(170.0, 380.0);
            let dest_w = (total - file_w - 24.0 - 160.0 - 30.0).max(200.0);
            egui::ScrollArea::vertical().max_height(list_h).auto_shrink([false, true]).show(ui, |ui| {
                egui::Grid::new("plan-rows").num_columns(4).striped(true).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
                    ui.label("");
                    ui.label(egui::RichText::new("File").strong());
                    ui.label(egui::RichText::new("Library").strong());
                    ui.label(egui::RichText::new("Goes to").strong());
                    ui.end_row();
                    for (i, (r, d)) in rows.iter_mut().zip(&dests).enumerate() {
                        ui.checkbox(&mut r.include, "");
                        let name = r.from.file_name().unwrap_or_default().to_string_lossy().to_string();
                        let ink = if r.include { p.ink } else { p.muted };
                        ui.scope(|ui| {
                            ui.set_width(file_w);
                            ui.add(egui::Label::new(egui::RichText::new(&name).color(ink)).truncate()).on_hover_text(r.from.display().to_string());
                        });
                        if r.info.is_some() {
                            egui::ComboBox::from_id_salt(("plan-cat", i)).width(150.0).selected_text(library::label(&r.category)).show_ui(ui, |ui| {
                                for (id, label) in library::CATEGORIES {
                                    let set = settings.root(id).is_some();
                                    let text = if set { label.to_string() } else { format!("{label} (no folder set)") };
                                    ui.add_enabled_ui(set, |ui| ui.selectable_value(&mut r.category, id.to_string(), text));
                                }
                            });
                        } else {
                            ui.label("—");
                        }
                        let (text, color) = match d {
                            _ if !r.include => ("Left out".to_string(), p.muted),
                            Ok(d) if d.skipped => ("Skipped (no new show folder)".to_string(), p.muted),
                            Ok(d) => {
                                let rel = d.to.strip_prefix(&d.root).unwrap_or(&d.to).display().to_string();
                                let mut t = format!("{}  ›  {rel}", library::label(&r.category));
                                if r.subs > 0 {
                                    t += &format!("   + {} extra file(s)", r.subs);
                                }
                                if d.new_folder {
                                    t += "   (new folder)";
                                }
                                (t, if d.new_folder { p.amber } else { p.ink })
                            }
                            Err(e) => (format!("⚠ {e}"), p.red),
                        };
                        let hover = d.as_ref().map(|d| d.to.display().to_string()).unwrap_or_default();
                        ui.scope(|ui| {
                            ui.set_width(dest_w);
                            ui.add(egui::Label::new(egui::RichText::new(text).color(color)).truncate()).on_hover_text(hover);
                        });
                        ui.end_row();
                    }
                });
            });

            ui.add_space(8.0);
            let problems = rows.iter().zip(&dests).filter(|(r, d)| r.include && d.is_err()).count();
            let mut summary = format!("{} file(s) will be {}.", go.len(), past(&action).to_lowercase());
            if new_count > 0 {
                summary += &format!(" {new_count} new TV show folder(s) will be created.");
            }
            if problems > 0 {
                summary += &format!(" {problems} can't be sorted and will be left where they are.");
            }
            if *review > 0 {
                summary += &format!(" {review} close call(s) aren't included: accept them first.");
            }
            ui.label(summary);
            if matches!(action.as_str(), "move" | "keeplink") {
                ui.label(egui::RichText::new("Files are moved off this computer: large files to a NAS can take a while. Undo moves them back.").small().color(p.muted));
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let label = format!("✔ {} {} file(s)", verb(&action), go.len());
                if ui.add_enabled(!go.is_empty(), egui::Button::new(egui::RichText::new(label).strong()).min_size(vec2(170.0, 32.0))).clicked() {
                    confirm = true;
                }
                if ui.add(egui::Button::new("Cancel").min_size(vec2(100.0, 32.0))).clicked() {
                    cancel = true;
                }
            });
        });

        if confirm {
            let plan = self.plan.take().expect("plan");
            let jobs: Vec<Job> = go
                .iter()
                .filter_map(|&i| dests[i].as_ref().ok().map(|d| Job { from: plan.rows[i].from.clone(), to: d.to.clone(), title: plan.rows[i].title.clone() }))
                .collect();
            let failed: Vec<String> = plan.rows.iter().zip(&dests).filter(|(r, _)| r.include).filter_map(|(r, d)| d.as_ref().err().map(|e| format!("{}: {e}", r.from.display()))).collect();
            self.run_jobs(ctx, jobs, plan.review, failed);
        } else if cancel {
            self.plan = None;
            self.status = "Nothing was moved.".into();
        }
    }

    fn undo(&mut self) {
        let Some(batch) = self.history.pop() else {
            self.status = "Nothing to undo.".into();
            return;
        };
        let mut n = 0;
        for op in batch.ops.iter().rev() {
            let (src, dst) = (PathBuf::from(&op.src), PathBuf::from(&op.dst));
            if transfer::undo_action(&op.action, &src, &dst).is_ok() {
                n += 1;
                if let Some(i) = self.items.iter_mut().find(|i| i.file == dst) {
                    i.file = src;
                }
            }
        }
        self.status = format!("Restored {n} of {} operation(s) from {}.", batch.ops.len(), batch.time);
        if let Err(e) = config::save_history(&self.history) {
            self.status += &format!(" Couldn't save the rename history: {e}");
        }
    }

    fn align(&mut self, files: bool, up: bool) {
        let Some(i) = self.selected else { return };
        let j = if up { i.checked_sub(1) } else { (i + 1 < self.items.len()).then_some(i + 1) };
        let Some(j) = j else { return };
        if files {
            let (a, b) = (self.items[i].file.clone(), self.items[j].file.clone());
            self.items[i].file = b;
            self.items[j].file = a;
        } else {
            let a = self.items[i].name.take();
            self.items[i].name = self.items[j].name.take();
            self.items[j].name = a;
        }
        self.selected = Some(j);
    }

    // ---- menus -------------------------------------------------------------

    /// RenamePanel.createFetchPopup: "Fetch & Match Data".
    fn fetch_menu(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let p = self.pal;
        let mut pick = None;
        let needs = |key: &str| if key.trim().is_empty() { "  (needs API key)" } else { "" };
        menu_header(ui, &p, "Episode Mode:");
        if menu_item(ui, &p, Icon::Tv, "TVmaze", true) {
            pick = Some(Mode::Lookup(Source::TvMaze));
        }
        if menu_item(ui, &p, Icon::Episodes, &format!("TheMovieDB{}", needs(&self.cfg.tmdb_api_key)), true) {
            pick = Some(Mode::Lookup(Source::TmdbTv));
        }
        if menu_item(ui, &p, Icon::Episodes, &format!("TheTVDB{}", needs(&self.cfg.tvdb_api_key)), true) {
            pick = Some(Mode::Lookup(Source::Tvdb));
        }
        ui.separator();
        menu_header(ui, &p, "Movie Mode:");
        if menu_item(ui, &p, Icon::Movie, &format!("TheMovieDB{}", needs(&self.cfg.tmdb_api_key)), true) {
            pick = Some(Mode::Lookup(Source::TmdbMovies));
        }
        ui.separator();
        menu_header(ui, &p, "Smart Mode:");
        if menu_item(ui, &p, Icon::Auto, "Autodetect", true) {
            pick = Some(Mode::Auto);
        }
        ui.separator();
        menu_header(ui, &p, "Options:");
        if menu_item(ui, &p, Icon::Pencil, "Edit Format", true) {
            self.open_prefs(0);
        }
        if menu_item(ui, &p, Icon::Preferences, "Preferences", true) {
            self.open_prefs(2);
        }
        if let Some(m) = pick {
            self.start_match(ctx, m);
        }
    }

    /// RenamePanel.createSettingsPopup: "Rename Options".
    fn rename_options_menu(&mut self, ui: &mut egui::Ui) {
        let p = self.pal;
        let mut changed = false;
        menu_header(ui, &p, "Extension:");
        for (id, label, icon) in [("preserve", "Preserve", Icon::Check), ("override", "Override", Icon::Pencil)] {
            let mark = if self.cfg.extension == id { "● " } else { "   " };
            if menu_item(ui, &p, icon, &format!("{mark}{label}"), true) {
                self.cfg.extension = id.into();
                changed = true;
            }
        }
        ui.separator();
        menu_header(ui, &p, "Action:");
        for (id, label, icon) in
            [("move", "Move", Icon::Arrow), ("copy", "Copy", Icon::Copy), ("keeplink", "Keeplink", Icon::Link), ("symlink", "Symlink", Icon::Link), ("hardlink", "Hardlink", Icon::Link)]
        {
            let mark = if self.cfg.action == id { "● " } else { "   " };
            if menu_item(ui, &p, icon, &format!("{mark}{label}"), true) {
                self.cfg.action = id.into();
                changed = true;
            }
        }
        ui.separator();
        menu_header(ui, &p, "Destination:");
        for (sort, label, icon) in [(false, "Rename in place", Icon::Rename), (true, "Sort into library (asks first)", Icon::Folder)] {
            let mark = if self.cfg.library_sort == sort { "● " } else { "   " };
            if menu_item(ui, &p, icon, &format!("{mark}{label}"), true) {
                self.cfg.library_sort = sort;
                changed = true;
                if sort && !self.cfg.library_ready() {
                    self.open_prefs(4);
                    self.status = "Choose your library folders, then press Save.".into();
                }
            }
        }
        if menu_item(ui, &p, Icon::Gear, "Library folders…", true) {
            self.open_prefs(4);
        }
        if changed {
            self.prefs = self.cfg.clone();
            self.save_cfg();
        }
    }

    fn presets_menu(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let p = self.pal;
        menu_header(ui, &p, "Presets:");
        let mut run = None;
        let mut remove = None;
        for (i, pr) in self.cfg.presets.iter().enumerate() {
            ui.horizontal(|ui| {
                if ui.small_button("✖").on_hover_text("Delete preset").clicked() {
                    remove = Some(i);
                }
                if menu_item(ui, &p, Icon::Presets, &format!("{}  ({})", pr.name, Mode::from_id(&pr.source).label()), true) {
                    run = Some(pr.clone());
                }
            });
        }
        if self.cfg.presets.is_empty() {
            ui.weak("No presets yet");
        }
        ui.separator();
        if menu_item(ui, &p, Icon::Save, "Save current format as preset…", true) {
            self.preset_open = true;
            self.preset_name.clear();
            self.preset_source = self.last_mode.id().into();
        }
        if let Some(i) = remove {
            self.cfg.presets.remove(i);
            self.prefs.presets = self.cfg.presets.clone();
            self.save_cfg();
        }
        // RenamePanel$ApplyPresetAction: use the preset's format and match with its source.
        if let Some(pr) = run {
            let mode = Mode::from_id(&pr.source);
            if mode == Mode::Lookup(Source::TmdbMovies) {
                self.cfg.movie_format = pr.format;
            } else {
                self.cfg.tv_format = pr.format;
            }
            self.start_match(ctx, mode);
        }
    }

    fn open_prefs(&mut self, tab: usize) {
        self.prefs = self.cfg.clone();
        self.prefs_tab = tab;
        self.panel = Panel::Preferences;
    }

    // ---- panels --------------------------------------------------------------

    fn rename_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let p = self.pal;
        if let Some(i) = self.selected {
            if ui.input(|k| k.key_pressed(egui::Key::Delete)) && !ctx.egui_wants_keyboard_input() && i < self.items.len() {
                self.items.remove(i);
                self.selected = None;
            }
        }
        let full = ui.available_rect_before_wrap();
        let mid_w = 124.0;
        let list_w = (full.width() - mid_w - 24.0) / 2.0;
        let left = Rect::from_min_size(full.min, vec2(list_w, full.height()));
        let mid = Rect::from_min_size(pos2(left.right() + 12.0, full.top()), vec2(mid_w, full.height()));
        let right = Rect::from_min_size(pos2(mid.right() + 12.0, full.top()), vec2(list_w, full.height()));
        ui.allocate_rect(full, Sense::hover());

        let originals: Vec<Row> = self
            .items
            .iter()
            .map(|i| Row { icon: Some(file_icon(&i.file)), text: i.file.file_name().unwrap_or_default().to_string_lossy().to_string(), color: p.ink })
            .collect();
        let preserve = self.cfg.extension != "override";
        let ext = |f: &Path| if preserve { ext_of(f) } else { String::new() };
        let news: Vec<Row> = self
            .items
            .iter()
            .map(|i| match &i.name {
                Some(n) if n.review => {
                    Row { icon: Some(file_icon(&i.file)), text: format!("⚠ {}{}   ({:.0}%)", n.text, ext(&i.file), n.conf * 100.0), color: p.amber }
                }
                Some(n) => Row { icon: Some(file_icon(&i.file)), text: format!("{}{}", n.text, ext(&i.file)), color: p.ink },
                None => Row { icon: None, text: i.file.file_name().unwrap_or_default().to_string_lossy().to_string(), color: p.muted },
            })
            .collect();

        let (lt, lrows) = list_card(ui, &p, left, "Original Files", &originals, &mut self.selected, "Drag & drop video files or folders here\nor use Load");
        let (rt, rrows) = list_card(ui, &p, right, "New Names", &news, &mut self.selected, "Press Match to fill in the new names");

        // Row actions: double-click accepts a close call; right-click offers Accept / Remove.
        let mut accept = None;
        let mut remove = None;
        for (i, r) in lrows.iter().enumerate().chain(rrows.iter().enumerate()) {
            if r.double_clicked() {
                accept = Some(i);
            }
            let can_accept = self.items.get(i).is_some_and(|it| it.name.as_ref().is_some_and(|n| n.review));
            egui::Popup::context_menu(r).show(|ui| {
                if menu_item(ui, &p, Icon::Check, "Accept match", can_accept) {
                    accept = Some(i);
                }
                if menu_item(ui, &p, Icon::Exclude, "Remove from list", true) {
                    remove = Some(i);
                }
            });
        }
        if let Some(n) = accept.and_then(|i| self.items.get_mut(i)).and_then(|it| it.name.as_mut()) {
            n.review = false;
        }
        if let Some(i) = remove.filter(|&i| i < self.items.len()) {
            self.items.remove(i);
            self.selected = None;
        }

        // Original Files toolbar: Align Down, Align Up, Exclude, Load | Clear All, History, Presets, Undo.
        let mut tb = ui.new_child(UiBuilder::new().max_rect(lt).layout(egui::Layout::left_to_right(egui::Align::Center)));
        tb.spacing_mut().item_spacing.x = 4.0;
        tb.add_space(((lt.width() - 8.0 * 36.0 - 16.0) / 2.0).max(0.0));
        let has_sel = self.selected.is_some();
        if icons::button(&mut tb, &p, Icon::Down, "Align Down", has_sel).clicked() {
            self.align(true, false);
        }
        if icons::button(&mut tb, &p, Icon::Up, "Align Up", has_sel).clicked() {
            self.align(true, true);
        }
        if icons::button(&mut tb, &p, Icon::Exclude, "Exclude Selected Items", has_sel).clicked() {
            if let Some(i) = self.selected.take().filter(|&i| i < self.items.len()) {
                self.items.remove(i);
            }
        }
        let load = icons::button(&mut tb, &p, Icon::Folder, "Load Files", true);
        egui::Popup::menu(&load).id(Id::unique("load-files")).show(|ui| {
            if menu_item(ui, &p, Icon::Folder, "Select Folders", true) {
                let dirs = rfd::FileDialog::new().pick_folders().unwrap_or_default();
                self.add_paths(&dirs);
            }
            if menu_item(ui, &p, Icon::Video, "Select Files", true) {
                let files = rfd::FileDialog::new().add_filter("Videos", MEDIA_EXT).pick_files().unwrap_or_default();
                self.add_paths(&files);
            }
        });
        tb.add_space(8.0);
        if icons::button(&mut tb, &p, Icon::Clear, "Clear All", !self.items.is_empty()).clicked() {
            self.items.clear();
            self.selected = None;
        }
        if icons::button(&mut tb, &p, Icon::History, "Open History", true).clicked() {
            self.history_open = true;
        }
        let presets = icons::button(&mut tb, &p, Icon::Presets, "Presets", true);
        egui::Popup::menu(&presets).id(Id::unique("presets")).show(|ui| self.presets_menu(ui, ctx));
        if icons::button(&mut tb, &p, Icon::Undo, "Undo the last rename", !self.history.is_empty()).clicked() {
            self.undo();
        }

        // New Names toolbar: Align Down, Align Up, Load, Fetch Data | Settings (Rename Options).
        let mut tb = ui.new_child(UiBuilder::new().max_rect(rt).layout(egui::Layout::left_to_right(egui::Align::Center)));
        tb.spacing_mut().item_spacing.x = 4.0;
        tb.add_space(((rt.width() - 5.0 * 36.0 - 8.0) / 2.0).max(0.0));
        if icons::button(&mut tb, &p, Icon::Down, "Align Down", has_sel).clicked() {
            self.align(false, false);
        }
        if icons::button(&mut tb, &p, Icon::Up, "Align Up", has_sel).clicked() {
            self.align(false, true);
        }
        if icons::button(&mut tb, &p, Icon::Folder, "Load names from a text file (one per line)", !self.items.is_empty()).clicked() {
            if let Some(f) = rfd::FileDialog::new().add_filter("Text", &["txt", "list"]).pick_file() {
                let lines: Vec<String> = std::fs::read_to_string(f).unwrap_or_default().lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect();
                for (item, line) in self.items.iter_mut().zip(lines) {
                    item.name = Some(NewName { text: names::clean_path(&line), review: false, conf: 1.0, lib: None });
                }
            }
        }
        let fetch = icons::button(&mut tb, &p, Icon::Fetch, "Fetch Data", !self.busy);
        egui::Popup::menu(&fetch).id(Id::unique("fetch-names")).show(|ui| self.fetch_menu(ui, ctx));
        tb.add_space(8.0);
        let settings = icons::button(&mut tb, &p, Icon::Gear, "Rename Options", true);
        egui::Popup::menu(&settings).id(Id::unique("rename-options")).show(|ui| self.rename_options_menu(ui));

        // Middle: Match above Rename, icon over text, 30px apart (RenamePanel layout "gapy 30px").
        let mut col = ui.new_child(UiBuilder::new().max_rect(mid).layout(egui::Layout::top_down(egui::Align::Center)));
        col.add_space((mid.height() / 2.0 - 110.0).max(10.0));
        let ready = !self.busy && !self.items.is_empty();
        let tip = if self.cfg.match_auto { "Match now (right-click: choose the data source)" } else { "Fetch & Match Data" };
        let m = big_button(&mut col, &p, Icon::Match, "Match", ready).on_hover_text(tip);
        if self.cfg.match_auto {
            if m.clicked() {
                self.start_match(ctx, self.last_mode);
            }
            egui::Popup::context_menu(&m).id(Id::unique("fetch-ctx")).show(|ui| self.fetch_menu(ui, ctx));
        } else {
            egui::Popup::menu(&m).id(Id::unique("fetch-main")).show(|ui| self.fetch_menu(ui, ctx));
        }
        col.add_space(30.0);
        let has_names = self.items.iter().any(|i| i.name.is_some());
        let tip = if self.cfg.library_sort { "Sort the matched files into your library (you confirm first; right-click: Rename Options)" } else { "Rename the matched files (right-click: Rename Options)" };
        let r = big_button(&mut col, &p, Icon::Arrow, "Rename", !self.busy && has_names).on_hover_text(tip);
        if r.clicked() {
            self.rename(ctx);
        }
        egui::Popup::context_menu(&r).id(Id::unique("rename-ctx")).show(|ui| self.rename_options_menu(ui));
        col.add_space(14.0);
        col.label(egui::RichText::new(format!("Action: {}", self.cfg.action)).small().color(p.muted));
        if self.cfg.library_sort {
            col.label(egui::RichText::new("Sorts into library").small().color(p.accent));
        }
        col.label(egui::RichText::new(format!("Mode: {}", self.last_mode.label())).small().color(p.muted));
    }

    fn episodes_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let p = self.pal;
        let full = ui.available_rect_before_wrap();
        ui.allocate_rect(full, Sense::hover());
        let bar = Rect::from_min_size(full.min, vec2(full.width(), 54.0));
        theme::card(ui.painter(), bar, 6.0, p.panel, p.card, p.border, p.dark);
        let mut row = ui.new_child(UiBuilder::new().max_rect(bar.shrink2(vec2(12.0, 8.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
        egui::ComboBox::from_id_salt("ep-src").width(150.0).selected_text(Mode::Lookup(self.list_source).label()).show_ui(&mut row, |ui| {
            for s in Source::ALL {
                ui.selectable_value(&mut self.list_source, s, Mode::Lookup(s).label());
            }
        });
        let field = row.add(egui::TextEdit::singleline(&mut self.query).hint_text("Show or movie name").desired_width((bar.width() - 660.0).max(160.0)));
        if field.lost_focus() && row.input(|i| i.key_pressed(egui::Key::Enter)) {
            self.start_search(ctx);
        }
        // EpisodeListPanel: season spinner, sort order, language.
        egui::ComboBox::from_id_salt("ep-season")
            .width(110.0)
            .selected_text(if self.season == 0 { "All Seasons".to_string() } else { format!("Season {}", self.season) })
            .show_ui(&mut row, |ui| {
                ui.selectable_value(&mut self.season, 0, "All Seasons");
                for s in 1..=40 {
                    ui.selectable_value(&mut self.season, s, format!("Season {s}"));
                }
            });
        egui::ComboBox::from_id_salt("ep-sort").width(110.0).selected_text(if self.airdate_order { "Airdate Order" } else { "Season Order" }).show_ui(&mut row, |ui| {
            ui.selectable_value(&mut self.airdate_order, true, "Airdate Order");
            ui.selectable_value(&mut self.airdate_order, false, "Season Order");
        });
        let lang_name = LANGUAGES.iter().find(|(c, _)| *c == self.cfg.language).map_or("English", |(_, n)| n);
        let before = self.cfg.language.clone();
        egui::ComboBox::from_id_salt("ep-lang").width(100.0).selected_text(lang_name).show_ui(&mut row, |ui| {
            for (code, name) in LANGUAGES {
                ui.selectable_value(&mut self.cfg.language, code.to_string(), name);
            }
        });
        if before != self.cfg.language {
            self.prefs.language = self.cfg.language.clone();
            self.save_cfg();
        }
        row.add_space(8.0);
        if icons::text_button(&mut row, &p, Icon::Find, "Find", !self.busy && !self.query.trim().is_empty()).clicked() {
            self.start_search(ctx);
        }

        // "Search Results": a History tab plus one tab per search.
        let res = Rect::from_min_max(pos2(full.left(), bar.bottom() + 14.0), full.max);
        theme::card(ui.painter(), res, 6.0, p.panel, p.bg, p.border, p.dark);
        ui.painter().text(res.left_top() + vec2(12.0, 8.0), egui::Align2::LEFT_TOP, "Search Results", FontId::proportional(13.0), p.muted);
        let strip_rect = Rect::from_min_size(res.left_top() + vec2(12.0, 28.0), vec2(res.width() - 24.0, 28.0));
        let mut strip = ui.new_child(UiBuilder::new().max_rect(strip_rect).layout(egui::Layout::left_to_right(egui::Align::Center)));
        let mut close = None;
        if tab_button(&mut strip, &p, Some(Icon::Find), "History", self.tab == 0).clicked() {
            self.tab = 0;
        }
        for (i, t) in self.tabs.iter().enumerate() {
            let label = format!("{} ({})", t.title, t.source.label());
            if tab_button(&mut strip, &p, Some(if t.source.is_movie() { Icon::Movie } else { Icon::Episodes }), &label, self.tab == i + 1).clicked() {
                self.tab = i + 1;
            }
            if strip.small_button("✖").on_hover_text("Close tab").clicked() {
                close = Some(i);
            }
        }
        if let Some(i) = close {
            self.tabs.remove(i);
            self.tab = self.tab.min(self.tabs.len());
        }

        let body = Rect::from_min_max(res.left_top() + vec2(12.0, 60.0), res.right_bottom() - vec2(12.0, if self.tab == 0 { 12.0 } else { 48.0 }));
        theme::well(ui.painter(), body, 4.0, p.field, p.line);
        let mut inner = ui.new_child(UiBuilder::new().max_rect(body.shrink(6.0)));
        if self.tab == 0 {
            // HistoryPanel columns: TV Series | Number of Episodes | Duration.
            let mut open = None;
            egui::ScrollArea::vertical().id_salt("hist").auto_shrink(false).show(&mut inner, |ui| {
                egui::Grid::new("hist-grid").striped(true).num_columns(3).min_col_width(160.0).show(ui, |ui| {
                    ui.strong("TV Series");
                    ui.strong("Number of Episodes");
                    ui.strong("Duration");
                    ui.end_row();
                    for (i, t) in self.tabs.iter().enumerate() {
                        if ui.link(format!("{} ({})", t.title, t.source.label())).clicked() {
                            open = Some(i + 1);
                        }
                        ui.label(if t.source.is_movie() { format!("{} movies", t.movies.len()) } else { t.episodes.len().to_string() });
                        ui.label(format!("{} ms", t.millis));
                        ui.end_row();
                    }
                });
                if self.tabs.is_empty() {
                    ui.add_space(8.0);
                    ui.weak("Type a show or movie name and press Find.");
                }
            });
            if let Some(t) = open {
                self.tab = t;
            }
        } else if let Some(t) = self.tabs.get(self.tab - 1) {
            let lines = tab_lines(t, self.season, self.airdate_order);
            let movie = t.source.is_movie();
            egui::ScrollArea::vertical().id_salt(("tab", self.tab)).auto_shrink(false).show_rows(&mut inner, ROW_H - 6.0, lines.len(), |ui, range| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for i in range {
                    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H - 6.0), Sense::hover());
                    if i % 2 == 1 {
                        ui.painter().rect_filled(r, 0.0, p.card);
                    }
                    icons::draw(ui.painter(), if movie { Icon::Movie } else { Icon::Video }, Rect::from_min_size(r.left_top() + vec2(4.0, 3.0), vec2(16.0, 16.0)));
                    ui.painter().text(r.left_center() + vec2(26.0, 0.0), egui::Align2::LEFT_CENTER, &lines[i], FontId::proportional(13.0), p.ink);
                }
            });
            let title = t.title.clone();
            let tbr = Rect::from_min_max(pos2(res.left() + 12.0, res.bottom() - 42.0), res.right_bottom() - vec2(12.0, 6.0));
            let mut tb = ui.new_child(UiBuilder::new().max_rect(tbr).layout(egui::Layout::left_to_right(egui::Align::Center)));
            tb.spacing_mut().item_spacing.x = 8.0;
            let text = lines.join("\n");
            if icons::text_button(&mut tb, &p, Icon::Copy, "Copy", !lines.is_empty()).clicked() {
                ctx.copy_text(text.clone());
                self.status = format!("Copied {} line(s).", lines.len());
            }
            if icons::text_button(&mut tb, &p, Icon::Save, "Save…", !lines.is_empty()).clicked() {
                if let Some(f) = rfd::FileDialog::new().set_file_name(format!("{}.txt", names::clean_path(&title))).save_file() {
                    self.status = match std::fs::write(&f, text) {
                        Ok(()) => format!("Saved {}", f.display()),
                        Err(e) => format!("Couldn't save: {e}"),
                    };
                }
            }
            tb.label(egui::RichText::new(format!("{} item(s)", lines.len())).color(p.muted));
        }
    }

    // ---- updating Media Renamer itself ------------------------------------------

    fn check_for_update(&mut self, ctx: &egui::Context, manual: bool) {
        if self.updates.checking || self.updates.downloading.is_some() {
            return;
        }
        self.updates.checking = true;
        if manual {
            self.updates.note = "Checking GitHub…".into();
        }
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Msg::UpdateChecked(update::check(), manual));
            ctx.request_repaint();
        });
    }

    fn update_checked(&mut self, r: Result<update::Check, String>, manual: bool) {
        let u = &mut self.updates;
        u.checking = false;
        let current = update::current();
        match r {
            Ok(update::Check::Available(rel)) => {
                u.note = format!("Media Renamer {} is available (you have {current}). Use the Update button at the bottom of the sidebar.", rel.version);
                if u.available.as_ref().is_none_or(|a| a.version != rel.version) {
                    u.error = None;
                    u.saved = None;
                }
                u.available = Some(rel);
            }
            Ok(update::Check::UpToDate { .. }) => {
                u.note = format!("You're up to date ({current}).");
                u.available = None;
            }
            // Without internet, an automatic check shows nothing; the note is there in Preferences › Updates.
            Err(e) => u.note = format!("Couldn't check: {e}. You have {current}."),
        }
        if manual {
            self.status = self.updates.note.clone();
        }
    }

    fn start_update(&mut self, ctx: &egui::Context) {
        let Some(rel) = self.updates.available.clone() else { return };
        if self.busy || self.plan.is_some() || self.updates.downloading.is_some() {
            return;
        }
        let u = &mut self.updates;
        u.error = None;
        u.cancel.store(false, Ordering::Relaxed);
        u.downloading = Some((0, rel.asset.size));
        let (tx, ctx, cancel) = (self.tx.clone(), ctx.clone(), u.cancel.clone());
        std::thread::spawn(move || {
            let res = update::install(
                &rel,
                &mut |got, total| {
                    let _ = tx.send(Msg::UpdateProgress(got, total));
                    ctx.request_repaint();
                },
                &cancel,
            );
            let _ = tx.send(Msg::UpdateDone(res));
            ctx.request_repaint();
        });
    }

    fn update_done(&mut self, ctx: &egui::Context, r: Result<update::Installed, String>) {
        let version = self.updates.available.as_ref().map(|a| a.version.clone()).unwrap_or_default();
        self.updates.downloading = None;
        match r {
            Ok(update::Installed::Restart(exe)) => {
                let mut cmd = std::process::Command::new(&exe);
                cmd.arg("--updated-from").arg(update::current());
                if let Some(dir) = exe.parent() {
                    cmd.current_dir(dir);
                }
                match cmd.spawn() {
                    Ok(_) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                    Err(e) => {
                        self.updates.open = false;
                        self.updates.available = None;
                        self.status = format!("Media Renamer {version} is installed, but it couldn't be started ({e}). Close this window and open Media Renamer again.");
                    }
                }
            }
            // Setup (from the new release) replaces the program once this window is closed, then starts it again.
            Ok(update::Installed::Handoff) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Ok(update::Installed::Saved(path, text)) => {
                self.status = text.clone();
                self.updates.saved = Some((text, path));
            }
            Err(e) if e == "Cancelled." => self.status = "Update cancelled.".into(),
            Err(e) => {
                self.status = format!("The update didn't work: {e}");
                self.updates.error = Some(e);
            }
        }
    }

    /// Bottom of the sidebar: the Update button when there is one, and the version.
    fn sidebar_version(&mut self, ui: &mut egui::Ui, r: Rect) {
        let p = self.pal;
        let label = Rect::from_min_max(pos2(r.left() + 4.0, r.bottom() - 28.0), pos2(r.right() - 4.0, r.bottom() - 8.0));
        let resp = ui.interact(label, Id::unique("sidebar-version"), Sense::click()).on_hover_text(format!("Media Renamer {}. Click for updates.", update::current()));
        let text = format!("Version {}", update::current());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, &text));
        let color = if resp.hovered() { p.ink } else { p.muted };
        ui.painter().text(label.center(), egui::Align2::CENTER_CENTER, &text, FontId::proportional(11.5), color);
        if resp.clicked() {
            self.open_prefs(6);
        }
        let Some(rel) = &self.updates.available else { return };
        let b = Rect::from_min_max(pos2(r.left() + 8.0, label.top() - 50.0), pos2(r.right() - 8.0, label.top() - 4.0));
        let resp = ui.interact(b, Id::unique("sidebar-update"), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Update to {}", rel.version)));
        let (top, bottom) = if resp.hovered() { (p.accent_top, p.accent_top) } else { (p.accent_top, p.accent_dark) };
        theme::gradient(ui.painter(), b, 6.0, top, bottom);
        let (line1, line2) = match self.updates.downloading {
            Some((got, total)) => ("Downloading".to_string(), format!("{}%", got * 100 / total.max(1))),
            None => ("⬆ Update".to_string(), format!("to {}", rel.version)),
        };
        ui.painter().text(b.center() - vec2(0.0, 9.0), egui::Align2::CENTER_CENTER, line1, FontId::proportional(13.5), Color32::WHITE);
        ui.painter().text(b.center() + vec2(0.0, 10.0), egui::Align2::CENTER_CENTER, line2, FontId::proportional(12.0), Color32::WHITE);
        let resp = resp.on_hover_text(format!("Media Renamer {} is out (you have {}). Click to see what's new and update.", rel.version, update::current()));
        if resp.clicked() {
            self.updates.open = true;
        }
    }

    /// The update window: what's new, then download and install, with progress and Cancel.
    fn update_window(&mut self, ctx: &egui::Context) {
        let Some(rel) = self.updates.available.clone() else {
            self.updates.open = false;
            return;
        };
        let p = self.pal;
        let blocked = self.busy || self.plan.is_some();
        let (mut close, mut go, mut cancel, mut reveal) = (false, false, false, None);
        let u = &self.updates;
        egui::Modal::new(Id::unique("update-window")).show(ctx, |ui| {
            ui.set_width(540.0);
            ui.heading(format!("Update to Media Renamer {}", rel.version));
            ui.label(
                egui::RichText::new(format!("You have {}. The download is {} from GitHub.", update::current(), transfer::size_text(rel.asset.size)))
                    .color(p.muted),
            );
            ui.add_space(8.0);
            if !rel.notes.trim().is_empty() {
                ui.label(egui::RichText::new("What's new").strong());
                egui::Frame::new().fill(p.field).stroke(Stroke::new(1.0, p.line)).corner_radius(4.0).inner_margin(8.0).show(ui, |ui| {
                    egui::ScrollArea::vertical().max_height(220.0).auto_shrink([false, true]).show(ui, |ui| {
                        ui.label(rel.notes.trim());
                    });
                });
            }
            ui.hyperlink_to("Release page on GitHub", &rel.page);
            ui.add_space(8.0);
            if let Some((text, path)) = &u.saved {
                ui.label(egui::RichText::new("✔ Downloaded and checked").strong().color(p.accent));
                ui.label(egui::RichText::new(text).color(p.ink));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new("Show the file").min_size(vec2(120.0, 30.0))).clicked() {
                        reveal = Some(path.clone());
                    }
                    if ui.add(egui::Button::new("Close").min_size(vec2(100.0, 30.0))).clicked() {
                        close = true;
                    }
                });
                return;
            }
            let how = if cfg!(target_os = "macos") {
                "The new version goes to your Downloads folder and opens. Then drag it into Applications and choose Replace."
            } else {
                "Media Renamer downloads it, checks it, then closes and opens again as the new version. Your settings, presets and rename history are kept."
            };
            ui.label(egui::RichText::new(how).color(p.muted));
            ui.add_space(8.0);
            if let Some((got, total)) = u.downloading {
                let f = got as f32 / total.max(1) as f32;
                ui.add(egui::ProgressBar::new(f).text(format!("Downloading… {:.0}%  ({} of {})", f * 100.0, transfer::size_text(got), transfer::size_text(total))));
                ui.add_space(6.0);
                if ui.add(egui::Button::new("Cancel").min_size(vec2(100.0, 30.0))).clicked() {
                    cancel = true;
                }
                return;
            }
            if let Some(e) = &u.error {
                ui.label(egui::RichText::new(format!("⚠ {e}")).color(p.red));
                ui.add_space(4.0);
            }
            if blocked {
                ui.label(egui::RichText::new("Finish the current lookup or rename first.").color(p.amber));
                ui.add_space(4.0);
            }
            ui.horizontal(|ui| {
                let label = if u.error.is_some() { "Try again" } else { "Update" };
                if ui.add_enabled(!blocked, egui::Button::new(egui::RichText::new(format!("⬆ {label}")).strong()).min_size(vec2(130.0, 30.0))).clicked() {
                    go = true;
                }
                if ui.add(egui::Button::new("Not now").min_size(vec2(100.0, 30.0))).clicked() {
                    close = true;
                }
            });
        });
        if go {
            self.start_update(ctx);
        }
        if cancel {
            self.updates.cancel.store(true, Ordering::Relaxed);
        }
        if let Some(path) = reveal {
            reveal_file(&path);
        }
        if close {
            self.updates.open = false;
        }
    }

    /// Media Renamer 1's Preferences: TV Format, Movie Format, Databases, Matching & Output, Appearance,
    /// plus Library and Updates.
    fn preferences_panel(&mut self, ui: &mut egui::Ui) {
        let p = self.pal;
        let full = ui.available_rect_before_wrap();
        ui.allocate_rect(full, Sense::hover());
        theme::card(ui.painter(), full, 6.0, p.panel, p.bg, p.border, p.dark);
        let strip_rect = Rect::from_min_size(full.left_top() + vec2(12.0, 10.0), vec2(full.width() - 24.0, 30.0));
        let mut strip = ui.new_child(UiBuilder::new().max_rect(strip_rect).layout(egui::Layout::left_to_right(egui::Align::Center)));
        let tabs = [
            (Icon::Pencil, "TV Format"),
            (Icon::Pencil, "Movie Format"),
            (Icon::Episodes, "Databases"),
            (Icon::Match, "Matching & Output"),
            (Icon::Folder, "Library"),
            (Icon::Gear, "Appearance"),
            (Icon::Fetch, "Updates"),
        ];
        // In a narrow window the tabs drop their icons, so all seven still fit.
        let gap = strip.spacing().item_spacing.x;
        let natural: f32 = tabs.iter().map(|(_, l)| strip.painter().layout_no_wrap(l.to_string(), FontId::proportional(13.0), p.ink).size().x + 38.0 + gap).sum();
        let with_icons = natural <= strip_rect.width();
        for (i, (icon, label)) in tabs.iter().enumerate() {
            if tab_button(&mut strip, &p, with_icons.then_some(*icon), label, self.prefs_tab == i).clicked() {
                self.prefs_tab = i;
            }
        }
        let body = Rect::from_min_max(full.left_top() + vec2(12.0, 46.0), full.right_bottom() - vec2(12.0, 54.0));
        theme::well(ui.painter(), body, 4.0, p.card, p.line);
        let mut inner = ui.new_child(UiBuilder::new().max_rect(body.shrink(14.0)));
        let mut asked = UpdateAsk::default();
        egui::ScrollArea::vertical().id_salt("prefs").auto_shrink(false).show(&mut inner, |ui| match self.prefs_tab {
            0 => format_editor(ui, &p, Kind::Episode, &mut self.prefs.tv_format),
            1 => format_editor(ui, &p, Kind::Movie, &mut self.prefs.movie_format),
            2 => databases_tab(ui, &p, &mut self.prefs),
            3 => matching_tab(ui, &p, &mut self.prefs),
            4 => library_tab(ui, &p, &mut self.prefs),
            5 => appearance_tab(ui, &mut self.prefs),
            _ => asked = updates_tab(ui, &p, &mut self.prefs, &self.updates),
        });
        if asked.check {
            self.check_for_update(ui.ctx(), true);
        }
        if asked.open {
            self.updates.open = true;
        }

        let bar = Rect::from_min_max(pos2(full.left() + 12.0, full.bottom() - 46.0), full.right_bottom() - vec2(12.0, 8.0));
        let mut b = ui.new_child(UiBuilder::new().max_rect(bar).layout(egui::Layout::right_to_left(egui::Align::Center)));
        b.spacing_mut().item_spacing.x = 8.0;
        if icons::text_button(&mut b, &p, Icon::Check, "Save", true).clicked() {
            let bad = [(&self.prefs.tv_format, "TV"), (&self.prefs.movie_format, "Movie")].into_iter().find(|(f, _)| f.matches('{').count() != f.matches('}').count());
            if let Some((_, which)) = bad {
                self.status = format!("The {which} format is invalid: unbalanced {{ }}.");
            } else {
                self.cfg = self.prefs.clone();
                self.pal = theme::palette(&self.cfg.theme);
                theme::apply(ui.ctx(), &self.pal);
                self.save_cfg();
                self.status = "Settings saved.".into();
            }
        }
        if icons::text_button(&mut b, &p, Icon::Exclude, "Cancel", self.prefs != self.cfg).clicked() {
            self.prefs = self.cfg.clone();
        }
        if icons::text_button(&mut b, &p, Icon::Copy, "Import from Media Renamer 1", true).clicked() {
            match Config::import_v1() {
                Some(c) => {
                    self.prefs = Config { presets: self.prefs.presets.clone(), ..c };
                    self.status = "Media Renamer 1 settings loaded: press Save to keep them.".into();
                }
                None => self.status = "No Media Renamer 1 settings were found.".into(),
            }
        }
        if self.prefs != self.cfg {
            b.label(egui::RichText::new("Unsaved changes").color(p.amber));
        }
    }
}

// ---- drawing helpers -------------------------------------------------------

struct Row {
    icon: Option<Icon>,
    text: String,
    color: Color32,
}

fn file_icon(f: &Path) -> Icon {
    if is_video(f) { Icon::Video } else { Icon::Subtitle }
}

fn menu_header(ui: &mut egui::Ui, p: &Palette, text: &str) {
    ui.label(egui::RichText::new(text).strong().color(p.muted));
}

/// A menu row with an icon; returns true when clicked.
fn menu_item(ui: &mut egui::Ui, p: &Palette, icon: Icon, text: &str, enabled: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width().max(230.0), 24.0), if enabled { Sense::click() } else { Sense::hover() });
    if resp.hovered() && enabled {
        theme::gradient(ui.painter(), rect, 3.0, p.hot_top, p.hot_bottom);
    }
    icons::draw(ui.painter(), icon, Rect::from_min_size(rect.left_top() + vec2(4.0, 3.0), vec2(18.0, 18.0)));
    ui.painter().text(rect.left_center() + vec2(30.0, 0.0), egui::Align2::LEFT_CENTER, text, FontId::proportional(13.0), if enabled { p.ink } else { p.muted });
    resp.clicked()
}

fn tab_button(ui: &mut egui::Ui, p: &Palette, icon: Option<Icon>, label: &str, active: bool) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(label.to_string(), FontId::proportional(13.0), p.ink);
    let text_x = if icon.is_some() { 30.0 } else { 10.0 };
    let (rect, resp) = ui.allocate_exact_size(vec2(galley.size().x + text_x + 8.0, 28.0), Sense::click());
    let (top, bottom) = if active { (p.hot_top, p.card) } else if resp.hovered() { (p.btn_top, p.btn_bottom) } else { (p.panel, p.bg) };
    theme::gradient(ui.painter(), rect, 4.0, top, bottom);
    ui.painter().rect_stroke(rect, 4.0, Stroke::new(1.0, if active { p.accent } else { p.line }), StrokeKind::Inside);
    if let Some(icon) = icon {
        icons::draw(ui.painter(), icon, Rect::from_min_size(rect.left_top() + vec2(8.0, 6.0), vec2(16.0, 16.0)));
    }
    ui.painter().galley(pos2(rect.left() + text_x, rect.center().y - galley.size().y / 2.0), galley, if active { p.ink } else { p.muted });
    resp
}

/// A tall raised button with the icon above the text, like FileBot's Match and Rename buttons.
fn big_button(ui: &mut egui::Ui, p: &Palette, icon: Icon, label: &str, enabled: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width() - 8.0, 84.0), if enabled { Sense::click() } else { Sense::hover() });
    theme::button_face(ui.painter(), rect, 8.0, p, resp.hovered(), resp.is_pointer_button_down_on(), enabled);
    icons::draw(ui.painter(), icon, Rect::from_center_size(rect.center_top() + vec2(0.0, 32.0), vec2(40.0, 40.0)));
    let fg = if enabled { p.ink } else { p.muted };
    ui.painter().text(rect.center_bottom() - vec2(0.0, 16.0), egui::Align2::CENTER_CENTER, label, FontId::proportional(15.0), fg);
    if !enabled {
        ui.painter().rect_filled(rect.shrink(1.0), 8.0, p.btn_bottom.gamma_multiply(0.55));
    }
    resp
}

/// A raised card with a title, a sunken list and room for a toolbar at the bottom.
/// Returns the toolbar rectangle and every row's response (for context menus and double-clicks).
fn list_card(ui: &mut egui::Ui, p: &Palette, rect: Rect, title: &str, rows: &[Row], selected: &mut Option<usize>, empty: &str) -> (Rect, Vec<egui::Response>) {
    theme::card(ui.painter(), rect, 8.0, p.panel, p.bg, p.border, p.dark);
    let head = Rect::from_min_size(rect.left_top() + vec2(1.0, 1.0), vec2(rect.width() - 2.0, 30.0));
    theme::gradient(ui.painter(), head, 7.0, p.hot_top, p.panel);
    ui.painter().text(head.left_center() + vec2(12.0, 0.0), egui::Align2::LEFT_CENTER, title, FontId::proportional(14.0), p.ink);
    ui.painter().text(head.right_center() - vec2(12.0, 0.0), egui::Align2::RIGHT_CENTER, rows.len().to_string(), FontId::proportional(12.0), p.muted);
    let well = Rect::from_min_max(rect.left_top() + vec2(8.0, 36.0), rect.right_bottom() - vec2(8.0, 46.0));
    theme::well(ui.painter(), well, 4.0, p.field, p.line);
    let mut child = ui.new_child(UiBuilder::new().max_rect(well.shrink(3.0)));
    let mut out = vec![];
    egui::ScrollArea::vertical().id_salt(title).auto_shrink(false).show(&mut child, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        if rows.is_empty() {
            ui.add_space(30.0);
            ui.vertical_centered(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(48.0, 48.0), Sense::hover());
                icons::draw(ui.painter(), Icon::Folder, r);
                ui.add_space(10.0);
                ui.label(egui::RichText::new(empty).color(p.muted));
            });
        }
        for (i, r) in rows.iter().enumerate() {
            let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
            let sel = *selected == Some(i);
            if sel {
                theme::gradient(ui.painter(), row, 3.0, p.accent_top, p.accent_dark);
            } else if i % 2 == 1 {
                ui.painter().rect_filled(row, 0.0, p.card);
            }
            if resp.hovered() && !sel {
                ui.painter().rect_stroke(row, 3.0, Stroke::new(1.0, p.mint_line), StrokeKind::Inside);
            }
            let painter = ui.painter_at(row);
            if let Some(icon) = r.icon {
                icons::draw(&painter, icon, Rect::from_min_size(row.left_top() + vec2(6.0, 5.0), vec2(18.0, 18.0)));
            }
            painter.text(row.left_center() + vec2(32.0, 0.0), egui::Align2::LEFT_CENTER, &r.text, FontId::proportional(13.5), if sel { Color32::WHITE } else { r.color });
            if resp.clicked() || resp.secondary_clicked() {
                *selected = Some(i);
            }
            out.push(resp.on_hover_text(&r.text));
        }
    });
    let toolbar = Rect::from_min_max(pos2(rect.left() + 8.0, rect.bottom() - 42.0), rect.right_bottom() - vec2(8.0, 6.0));
    (toolbar, out)
}

fn tab_lines(t: &SearchTab, season: u32, airdate: bool) -> Vec<String> {
    if t.source.is_movie() {
        return t.movies.iter().map(|m| format!("{} ({})", m.title, m.year)).collect();
    }
    let mut eps: Vec<&Episode> = t.episodes.iter().filter(|e| season == 0 || e.season == season).collect();
    if airdate {
        eps.sort_by(|a, b| a.airdate.cmp(&b.airdate).then(a.season.cmp(&b.season)).then(a.number.cmp(&b.number)));
    } else {
        eps.sort_by_key(|e| (e.season, e.number));
    }
    // EpisodeFormat's SxE style: "Show - 1x01 - Title".
    eps.iter().map(|e| format!("{} - {}x{:02} - {}   [{}]", e.series, e.season, e.number, e.title, e.airdate)).collect()
}

fn format_editor(ui: &mut egui::Ui, p: &Palette, kind: Kind, fmt: &mut String) {
    let (title, examples, default) = match kind {
        Kind::Episode => ("Episode Format", names::EPISODE_EXAMPLES, names::EPISODE_FORMAT),
        Kind::Movie => ("Movie Format", names::MOVIE_EXAMPLES, names::MOVIE_FORMAT),
    };
    ui.heading(title);
    ui.add(egui::TextEdit::multiline(fmt).desired_rows(2).desired_width(f32::INFINITY).font(egui::TextStyle::Monospace));
    let sample = match kind {
        Kind::Episode => HashMap::from([
            ("n", "Firefly".to_string()),
            ("s", "1".into()),
            ("e", "3".into()),
            ("s00e00", "S01E03".into()),
            ("sxe", "1x03".into()),
            ("t", "Bushwhacked".into()),
            ("airdate", "2002-09-27".into()),
            ("y", "2002".into()),
            ("ny", "Firefly (2002)".into()),
            ("ext", "mkv".into()),
        ]),
        Kind::Movie => HashMap::from([("n", "Serenity".to_string()), ("y", "2005".into()), ("ny", "Serenity (2005)".into()), ("ext", "mkv".into())]),
    };
    let balanced = fmt.matches('{').count() == fmt.matches('}').count();
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new("Preview:").color(p.muted));
        if balanced {
            ui.monospace(names::clean_path(&names::format(&fmt.replace('\n', ""), &sample)));
        } else {
            ui.label(egui::RichText::new("⚠ unbalanced { }").color(p.amber));
        }
    });
    ui.add_space(8.0);
    ui.label(egui::RichText::new("Syntax").strong());
    ui.label(
        egui::RichText::new("{n} name   {s} {e} season/episode   {s00e00} S01E02   {sxe} 1x02   {t} title   {airdate}   {y} year   {ny} name (year)   {ext} extension   / makes folders   methods: .colon(' - ') .space('.') .lower() .upper() .pad(2)")
            .color(p.muted),
    );
    ui.add_space(8.0);
    ui.label(egui::RichText::new("Examples (click one to use it)").strong());
    for ex in examples {
        if ui.link(egui::RichText::new(*ex).monospace()).clicked() {
            *fmt = ex.to_string();
        }
    }
    ui.add_space(8.0);
    if ui.button("Reset to default").clicked() {
        *fmt = default.into();
    }
}

fn databases_tab(ui: &mut egui::Ui, p: &Palette, c: &mut Config) {
    ui.heading("Databases");
    // Long v4 tokens need room: each key gets a full-width, taller field with its note underneath.
    let width = (ui.available_width() - 8.0).clamp(320.0, 900.0);
    for (label, value, note) in [
        ("TheMovieDB API key", &mut c.tmdb_api_key, "free at themoviedb.org/settings/api (v3 key or v4 token)"),
        ("TheTVDB API key", &mut c.tvdb_api_key, "from thetvdb.com/api-information"),
        ("TheTVDB subscriber PIN", &mut c.tvdb_pin, "only if your key requires one"),
    ] {
        ui.add_space(6.0);
        ui.label(egui::RichText::new(label).strong());
        ui.add(egui::TextEdit::singleline(value).password(true).min_size(vec2(width, 32.0)).desired_width(width).font(FontId::proportional(16.0)).margin(vec2(8.0, 7.0)));
        ui.label(egui::RichText::new(note).color(p.muted));
    }
    ui.add_space(14.0);
    ui.label(egui::RichText::new("TV lookup order (first confident match wins)").strong());
    // Enabled providers first in their order, then the disabled ones.
    let mut all: Vec<String> = c.tv_providers.clone();
    for id in ["tvmaze", "tmdb", "tvdb"] {
        if !all.iter().any(|x| x == id) {
            all.push(id.into());
        }
    }
    let mut enabled: Vec<bool> = all.iter().map(|id| c.tv_providers.contains(id)).collect();
    let mut swap = None;
    for (i, id) in all.iter().enumerate() {
        ui.horizontal(|ui| {
            let label = match id.as_str() {
                "tvmaze" => "TVmaze (no key needed)",
                "tmdb" => "TheMovieDB (needs API key)",
                _ => "TheTVDB (needs API key)",
            };
            ui.add_sized(vec2(260.0, 22.0), egui::Checkbox::new(&mut enabled[i], label));
            if icons::button(ui, p, Icon::Up, "Move up", i > 0).clicked() {
                swap = Some((i, i - 1));
            }
            if icons::button(ui, p, Icon::Down, "Move down", i + 1 < all.len()).clicked() {
                swap = Some((i, i + 1));
            }
        });
    }
    if let Some((a, b)) = swap {
        all.swap(a, b);
        enabled.swap(a, b);
    }
    c.tv_providers = all.into_iter().zip(enabled).filter(|(_, on)| *on).map(|(id, _)| id).collect();
    ui.add_space(6.0);
    ui.label(egui::RichText::new("Movies are looked up on TheMovieDB.").color(p.muted));
}

fn matching_tab(ui: &mut egui::Ui, p: &Palette, c: &mut Config) {
    ui.heading("Matching & Output");
    ui.horizontal(|ui| {
        ui.label("Auto-accept matches above");
        ui.add(egui::Slider::new(&mut c.auto_threshold, 0.5..=1.0).fixed_decimals(2));
    });
    ui.label(egui::RichText::new("Lower = fewer questions, more mistakes. Close calls are shown in amber and skipped until you accept them.").color(p.muted));
    ui.add_space(10.0);
    egui::Grid::new("mo").num_columns(2).spacing(vec2(12.0, 10.0)).show(ui, |ui| {
        ui.label("Default action");
        egui::ComboBox::from_id_salt("action").selected_text(c.action.clone()).show_ui(ui, |ui| {
            for a in ["move", "copy", "keeplink", "hardlink", "symlink"] {
                ui.selectable_value(&mut c.action, a.to_string(), a);
            }
        });
        ui.end_row();
        ui.label("Output folder");
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut c.output_dir).desired_width(320.0));
            if ui.button("Browse…").clicked() {
                if let Some(d) = rfd::FileDialog::new().pick_folder() {
                    c.output_dir = d.display().to_string();
                }
            }
        });
        ui.end_row();
        ui.label("");
        ui.label(egui::RichText::new("Blank = relative formats (e.g. Show/Season 1/...) are created next to the original file.").color(p.muted));
        ui.end_row();
        ui.label("Language");
        let name = LANGUAGES.iter().find(|(code, _)| *code == c.language).map_or("English", |(_, n)| n);
        egui::ComboBox::from_id_salt("lang").selected_text(name).show_ui(ui, |ui| {
            for (code, n) in LANGUAGES {
                ui.selectable_value(&mut c.language, code.to_string(), n);
            }
        });
        ui.end_row();
        ui.label("Keep lookups for");
        ui.horizontal(|ui| {
            ui.add(egui::DragValue::new(&mut c.cache_days).range(0..=90));
            ui.label("days (0 = always ask the databases)");
        });
        ui.end_row();
    });
    ui.add_space(8.0);
    ui.checkbox(&mut c.rename_sidecars, "Also move .nfo files and pictures with their video (subtitles are left where they are)");
    ui.checkbox(&mut c.match_auto, "Match immediately when Match is clicked (otherwise it opens the source menu)");
    ui.checkbox(&mut c.write_metadata, "Also write the title tag into the video file when renaming");
    ui.label(
        egui::RichText::new("MKV files are tagged with MKVToolNix's mkvpropedit (Media Renamer's bundled copy or an installed one). MP4 tags aren't written in this version. Only applies to Move and Copy.")
            .color(p.muted),
    );
}

fn library_tab(ui: &mut egui::Ui, p: &Palette, c: &mut Config) {
    ui.heading("Library");
    ui.label("Point each kind of media at its folder on your media server or NAS, e.g. \\\\NAS\\Media\\TV or a mapped drive like Z:\\TV.");
    ui.label(egui::RichText::new("Leave a folder blank if you don't use it: animated TV falls back to TV Shows, anime to Animated TV then TV Shows, and so on.").color(p.muted));
    ui.add_space(8.0);
    ui.checkbox(&mut c.library_sort, "Sort into these folders when I press Rename");
    ui.label(egui::RichText::new("You always get a list of where each file will go first, and are asked before any new TV show folder is made.").color(p.muted));
    ui.add_space(10.0);
    let width = (ui.available_width() - 260.0).clamp(240.0, 620.0);
    egui::Grid::new("library-folders").num_columns(3).spacing(vec2(10.0, 8.0)).show(ui, |ui| {
        for (id, label) in library::CATEGORIES {
            ui.label(egui::RichText::new(label).strong());
            let path = c.library_folders.entry(id.to_string()).or_default();
            ui.add_sized(vec2(width, 26.0), egui::TextEdit::singleline(path).hint_text("not used").margin(vec2(6.0, 4.0)));
            ui.horizontal(|ui| {
                if ui.button("Browse…").clicked() {
                    let mut dlg = rfd::FileDialog::new();
                    if !path.trim().is_empty() {
                        dlg = dlg.set_directory(path.trim());
                    }
                    if let Some(d) = dlg.pick_folder() {
                        *path = d.display().to_string();
                    }
                }
                let t = path.trim();
                if !t.is_empty() {
                    if folder_reachable(t) {
                        ui.label(egui::RichText::new("✔").color(p.mint));
                    } else {
                        ui.label(egui::RichText::new("⚠ can't reach").color(p.red)).on_hover_text("The folder doesn't exist or the NAS isn't connected.");
                    }
                }
            });
            ui.end_row();
        }
    });
    c.library_folders.retain(|_, v| !v.trim().is_empty());
    ui.add_space(10.0);
    ui.checkbox(&mut c.library_season_folders, "Put episodes in season folders (Show / Season 01 / episode)");
    ui.label(egui::RichText::new("Movies go straight into the Movies folder. No folder is made for them, but a movie that already has a folder there goes in it.").color(p.muted));
    ui.add_space(6.0);
    ui.label(
        egui::RichText::new(
            "Existing folders are reused when the name matches, ignoring case, punctuation, a year or [tags] (\"Doctor Who\" finds \"Doctor Who (2005)\"). \
             Whether a show is animated, anime or a documentary comes from the database lookup; you can change it per file before confirming. \
             If your TV or movie format already makes folders (e.g. {n}/Season {s}/...), those are used instead.",
        )
        .color(p.muted),
    );
}

/// Whether a folder exists, checked at most every few seconds: asking a NAS on every frame makes the
/// window sluggish (and slower still when the NAS is asleep).
fn folder_reachable(path: &str) -> bool {
    use std::sync::Mutex;
    static SEEN: Mutex<Option<HashMap<String, (bool, std::time::Instant)>>> = Mutex::new(None);
    let mut seen = SEEN.lock().unwrap();
    let map = seen.get_or_insert_with(HashMap::new);
    match map.get(path) {
        Some((ok, at)) if at.elapsed() < std::time::Duration::from_secs(5) => *ok,
        _ => {
            let ok = Path::new(path).is_dir();
            map.insert(path.to_string(), (ok, std::time::Instant::now()));
            ok
        }
    }
}

fn appearance_tab(ui: &mut egui::Ui, c: &mut Config) {
    ui.heading("Appearance");
    ui.label("Pick a look - it is applied as soon as you press Save.");
    ui.add_space(8.0);
    ui.horizontal_wrapped(|ui| {
        for name in theme::NAMES {
            let pal = theme::palette(name);
            let (rect, resp) = ui.allocate_exact_size(vec2(200.0, 140.0), Sense::click());
            let painter = ui.painter();
            theme::card(painter, rect, 8.0, pal.panel, pal.bg, if c.theme == name { pal.accent } else { pal.border }, pal.dark);
            let title = Rect::from_min_size(rect.min + vec2(1.0, 1.0), vec2(rect.width() - 2.0, 20.0));
            theme::gradient(painter, title, 7.0, pal.title_bottom, pal.title_top);
            painter.rect_filled(Rect::from_min_size(rect.min + vec2(8.0, 28.0), vec2(30.0, 80.0)), 3.0, pal.card);
            for (k, x) in [46.0, 128.0].iter().enumerate() {
                let r = Rect::from_min_size(rect.min + vec2(*x, 28.0), vec2(66.0, 80.0));
                theme::well(painter, r, 3.0, pal.field, pal.line);
                for j in 0..4 {
                    painter.rect_filled(Rect::from_min_size(r.min + vec2(4.0, 6.0 + j as f32 * 14.0), vec2(if k == 0 { 50.0 } else { 40.0 }, 6.0)), 2.0, pal.muted);
                }
            }
            theme::gradient(painter, Rect::from_min_size(rect.min + vec2(114.0, 56.0), vec2(12.0, 22.0)), 3.0, pal.accent_top, pal.accent_dark);
            painter.text(rect.center_bottom() - vec2(0.0, 16.0), egui::Align2::CENTER_CENTER, theme::label(name), FontId::proportional(13.0), pal.ink);
            if resp.clicked() {
                c.theme = name.into();
            }
        }
    });
}

/// What Preferences › Updates asked for.
#[derive(Default)]
struct UpdateAsk {
    check: bool,
    open: bool,
}

fn updates_tab(ui: &mut egui::Ui, p: &Palette, c: &mut Config, u: &Updates) -> UpdateAsk {
    let mut ask = UpdateAsk::default();
    ui.heading("Updates");
    ui.label(egui::RichText::new(format!("Media Renamer {}", update::current())).size(20.0).strong());
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        if ui.add_enabled(!u.checking && u.downloading.is_none(), egui::Button::new("Check for updates now")).clicked() {
            ask.check = true;
        }
        if u.checking {
            ui.spinner();
        }
        ui.label(egui::RichText::new(&u.note).color(p.muted));
    });
    if let Some(r) = &u.available {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(format!("Version {} is available.", r.version)).color(p.accent).strong());
            if ui.button("Update…").clicked() {
                ask.open = true;
            }
            ui.hyperlink_to("What's new", &r.page);
        });
    }
    ui.add_space(14.0);
    ui.checkbox(&mut c.check_updates, "Check for updates when Media Renamer starts");
    ui.label(
        egui::RichText::new(
            "A few seconds after starting, Media Renamer asks GitHub for the newest release. Nothing is downloaded until you press Update, \
             and nothing is shown when there's no internet. Press Save to keep this setting.",
        )
        .color(p.muted),
    );
    ui.add_space(8.0);
    let how = if cfg!(target_os = "macos") {
        "On a Mac, Update downloads the new version's disk image to your Downloads folder and opens it; drag the app into Applications and choose Replace."
    } else {
        "Update downloads only this computer's build from this project's GitHub releases, checks it against the checksum GitHub publishes, \
         puts it in place of this copy and starts it again."
    };
    ui.label(egui::RichText::new(how).color(p.muted));
    ui.add_space(8.0);
    ui.hyperlink_to("All releases on GitHub", format!("https://github.com/{}/releases", update::REPO));
    ask
}

/// Shows a file in Explorer / Finder / the file manager.
fn reveal_file(path: &Path) {
    #[cfg(windows)]
    let _ = std::process::Command::new("explorer").arg(format!("/select,{}", path.display())).spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg("-R").arg(path).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open").arg(path.parent().unwrap_or(Path::new("."))).spawn();
}

// ---- file actions --------------------------------------------------------------

fn verb(action: &str) -> &'static str {
    match action {
        "copy" => "Copy",
        "move" | "keeplink" => "Move",
        _ => "Link",
    }
}

/// "about 3 min"
fn time_left(secs: f64) -> String {
    if secs < 60.0 {
        format!("{:.0} s", secs.max(1.0))
    } else if secs < 3600.0 {
        format!("{:.0} min", (secs / 60.0).ceil())
    } else {
        format!("{:.0} h {:.0} min", (secs / 3600.0).floor(), ((secs % 3600.0) / 60.0).floor())
    }
}

fn past(action: &str) -> &'static str {
    match action {
        "copy" => "Copied",
        "move" | "keeplink" => "Moved",
        _ => "Linked",
    }
}

fn mkvpropedit() -> Option<PathBuf> {
    #[cfg(windows)]
    let known = {
        let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_default();
        vec![local.join("Programs/MediaRenamer/mkvtoolnix/mkvpropedit.exe"), PathBuf::from(r"C:\Program Files\MKVToolNix\mkvpropedit.exe")]
    };
    // Apps opened from Finder don't see the shell's PATH, so look where Homebrew and the MKVToolNix app put it.
    #[cfg(not(windows))]
    let known = {
        let mut v = vec![PathBuf::from("/opt/homebrew/bin/mkvpropedit"), PathBuf::from("/usr/local/bin/mkvpropedit"), PathBuf::from("/usr/bin/mkvpropedit")];
        for e in std::fs::read_dir("/Applications").into_iter().flatten().flatten() {
            if e.file_name().to_string_lossy().starts_with("MKVToolNix") {
                v.push(e.path().join("Contents/MacOS/mkvpropedit"));
            }
        }
        v
    };
    known
        .into_iter()
        .find(|p| p.exists())
        .or_else(|| std::process::Command::new("mkvpropedit").arg("--version").output().ok().filter(|o| o.status.success()).map(|_| PathBuf::from("mkvpropedit")))
}

/// Media Renamer's "write metadata": set the MKV title to the new name.
fn write_title(file: &Path, title: &str) -> bool {
    if !file.extension().is_some_and(|e| e.eq_ignore_ascii_case("mkv")) {
        return false;
    }
    let Some(exe) = mkvpropedit() else { return false };
    let mut cmd = std::process::Command::new(exe);
    cmd.arg(file).args(["--edit", "info", "--set"]).arg(format!("title={}", title.rsplit('/').next().unwrap_or(title)));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // no console window
    }
    cmd.status().is_ok_and(|s| s.success())
}

// ---- matching -----------------------------------------------------------------

fn episode_vals(ep: &Episode, ext: &str) -> HashMap<&'static str, String> {
    HashMap::from([
        ("n", ep.series.clone()),
        ("s", ep.season.to_string()),
        ("e", ep.number.to_string()),
        ("s00e00", format!("S{:02}E{:02}", ep.season, ep.number)),
        ("sxe", format!("{}x{:02}", ep.season, ep.number)),
        ("t", ep.title.clone()),
        ("airdate", ep.airdate.clone()),
        ("y", ep.year.clone()),
        ("ny", format!("{} ({})", ep.series, ep.year)),
        ("ext", ext.to_string()),
    ])
}

/// Decide episode or movie for each file (Autodetect or the chosen source), look each show or movie up
/// once, then fill the matching format. Answers below the auto-accept threshold are marked for review.
fn match_files(files: &[PathBuf], mode: Mode, cfg: &Config) -> (Vec<Option<NewName>>, String) {
    let api: Api = cfg.api();
    let order = cfg.tv_order();
    let mut groups: HashMap<PathBuf, usize> = HashMap::new();
    let mut errors = vec![];
    let mut out = vec![None; files.len()];
    let (mut n_eps, mut n_movies) = (0, 0);
    let mut movie_cache: HashMap<String, Option<(Movie, f32)>> = HashMap::new();
    let mut ep_cache: HashMap<String, Option<sources::ShowMatch>> = HashMap::new();
    // Every episode the files ask for, per show, so a source that lacks some of them isn't trusted.
    let mut wanted: HashMap<String, Vec<(u32, u32)>> = HashMap::new();
    for f in files {
        if let Some((show, s, e)) = names::parse_episode(&f.file_stem().unwrap_or_default().to_string_lossy()) {
            wanted.entry(show.to_lowercase()).or_default().push((s, e));
        }
    }
    for (i, f) in files.iter().enumerate() {
        let stem = f.file_stem().unwrap_or_default().to_string_lossy().to_string();
        let ext = f.extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_default();
        let kind = match mode {
            Mode::Lookup(s) if s.is_movie() => Kind::Movie,
            Mode::Lookup(_) => Kind::Episode,
            Mode::Auto => {
                let dir = f.parent().unwrap_or(Path::new(".")).to_path_buf();
                let n = *groups.entry(dir.clone()).or_insert_with(|| names::folder_number_groups(&dir));
                names::auto_kind(f, n)
            }
        };
        match kind {
            Kind::Movie => {
                n_movies += 1;
                let (title, year) = names::parse_movie(&stem);
                let m = movie_cache.entry(format!("{title}|{year:?}")).or_insert_with(|| sources::tmdb_movie(&api, &title, year).map_err(|e| errors.push(e)).ok());
                if let Some((m, conf)) = m {
                    let vals = HashMap::from([("n", m.title.clone()), ("y", m.year.clone()), ("ny", format!("{} ({})", m.title, m.year)), ("ext", ext.clone())]);
                    let lib = library::Info { kind: Kind::Movie, traits: m.traits, title: format!("{} ({})", m.title, m.year), season: 0 };
                    out[i] = Some(NewName {
                        text: names::clean_path(&names::format(&cfg.movie_format, &vals)),
                        review: *conf < cfg.auto_threshold,
                        conf: *conf,
                        lib: Some(lib),
                    });
                }
            }
            Kind::Episode => {
                n_eps += 1;
                let Some((show, s, e)) = names::parse_episode(&stem) else {
                    errors.push(format!("No season/episode number in \"{stem}\""));
                    continue;
                };
                let found = ep_cache.entry(show.to_lowercase()).or_insert_with(|| {
                    let res = match mode {
                        Mode::Lookup(src) => sources::episodes(&api, src, &show),
                        Mode::Auto if order.is_empty() => sources::episodes(&api, Source::TvMaze, &show),
                        Mode::Auto => sources::episodes_in_order(&api, &order, &show, cfg.auto_threshold, wanted.get(&show.to_lowercase()).map_or(&[], |v| v)),
                    };
                    res.map_err(|e| errors.push(e)).ok()
                });
                if let Some(m) = found {
                    if let Some(ep) = m.episodes.iter().find(|x| x.season == s && x.number == e) {
                        out[i] = Some(NewName {
                            text: names::clean_path(&names::format(&cfg.tv_format, &episode_vals(ep, &ext))),
                            review: m.confidence < cfg.auto_threshold,
                            conf: m.confidence,
                            lib: Some(library::Info { kind: Kind::Episode, traits: m.traits, title: ep.series.clone(), season: s }),
                        });
                    } else {
                        errors.push(format!("{} on {} has no S{s:02}E{e:02}", m.episodes.first().map_or(show.as_str(), |x| x.series.as_str()), m.source.label()));
                    }
                }
            }
        }
    }
    let matched = out.iter().filter(|n| n.is_some()).count();
    let review = out.iter().flatten().filter(|n| n.review).count();
    let mut status = format!("Matched {matched} of {} file(s).", files.len());
    if review > 0 {
        status += &format!(" {review} close call(s) in amber: double-click to accept.");
    }
    if mode == Mode::Auto {
        status = format!("Autodetect: {n_eps} episode(s), {n_movies} movie(s). {status}");
    }
    if !errors.is_empty() {
        errors.dedup();
        status += &format!(" {}", errors.join(" · "));
    }
    (out, status)
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = &ui.ctx().clone();
        let p = self.pal;
        while let Ok(m) = self.rx.try_recv() {
            // Only a finished lookup or rename ends "busy"; update messages come and go beside them.
            if matches!(m, Msg::Names(..) | Msg::Search(_) | Msg::Renamed(_)) {
                self.busy = false;
            }
            match m {
                Msg::UpdateChecked(r, manual) => self.update_checked(r, manual),
                Msg::UpdateProgress(got, total) => self.updates.downloading = Some((got, total)),
                Msg::UpdateDone(r) => self.update_done(ctx, r),
                Msg::Progress(s) => self.status = s,
                Msg::Renamed(d) => self.finish_rename(d),
                Msg::Names(files, names, s) => {
                    for (f, n) in files.iter().zip(names) {
                        if let Some(item) = self.items.iter_mut().find(|i| &i.file == f) {
                            item.name = n;
                        }
                    }
                    self.status = s;
                }
                Msg::Search(Ok(t)) => {
                    let what = if t.source.is_movie() { format!("{} movie(s)", t.movies.len()) } else { format!("{} episode(s)", t.episodes.len()) };
                    self.status = format!("Found {what} for \"{}\".", t.title);
                    self.tabs.push(t);
                    self.tab = self.tabs.len();
                }
                Msg::Search(Err(e)) => self.status = e,
            }
        }
        if let Some(due) = self.updates.due {
            if Instant::now() >= due {
                self.updates.due = None;
                self.check_for_update(ctx, false);
            } else {
                ctx.request_repaint_after(due - Instant::now());
            }
        }
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.clone()).iter().map(|f| f.path().to_path_buf()).collect();
        if !dropped.is_empty() {
            self.add_paths(&dropped);
            self.panel = Panel::Rename;
        }

        // Title banner.
        egui::Panel::top("banner").exact_size(46.0).frame(egui::Frame::NONE).show(ui, |ui| {
            let r = ui.max_rect();
            theme::gradient(ui.painter(), r, 0.0, p.title_bottom, p.title_top);
            ui.painter().line_segment([r.left_bottom(), r.right_bottom()], Stroke::new(1.0, p.border));
            if let Some(logo) = &self.logo {
                let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                ui.painter().image(logo.id(), Rect::from_center_size(r.left_center() + vec2(26.0, 0.0), vec2(32.0, 32.0)), uv, Color32::WHITE);
            }
            ui.painter().text(r.left_center() + vec2(50.0, 0.0), egui::Align2::LEFT_CENTER, APP_NAME, FontId::proportional(19.0), p.ink);
            let panel = match self.panel {
                Panel::Rename => "Rename",
                Panel::Episodes => "Episodes",
                Panel::Preferences => "Preferences",
            };
            ui.painter().text(r.right_center() - vec2(16.0, 0.0), egui::Align2::RIGHT_CENTER, panel, FontId::proportional(14.0), p.muted);
        });

        // Sidebar: FileBot's panel selector with big icons.
        egui::Panel::left("nav").exact_size(104.0).frame(egui::Frame::NONE).show(ui, |ui| {
            let r = ui.max_rect();
            theme::gradient(ui.painter(), r, 0.0, p.panel, p.bg);
            ui.painter().line_segment([r.right_top(), r.right_bottom()], Stroke::new(1.0, p.border));
            let mut y = r.top() + 12.0;
            for (panel, icon, label) in [(Panel::Rename, Icon::Rename, "Rename"), (Panel::Episodes, Icon::Episodes, "Episodes"), (Panel::Preferences, Icon::Preferences, "Preferences")] {
                let item = Rect::from_min_size(pos2(r.left() + 8.0, y), vec2(r.width() - 16.0, 86.0));
                let resp = ui.interact(item, Id::unique(("nav", label)), Sense::click());
                if self.panel == panel {
                    theme::card(ui.painter(), item, 8.0, p.hot_top, p.hot_bottom, p.accent, p.dark);
                } else if resp.hovered() {
                    theme::gradient(ui.painter(), item, 8.0, p.btn_top, p.btn_bottom);
                }
                icons::draw(ui.painter(), icon, Rect::from_center_size(item.center_top() + vec2(0.0, 34.0), vec2(48.0, 48.0)));
                ui.painter().text(item.center_bottom() - vec2(0.0, 12.0), egui::Align2::CENTER_CENTER, label, FontId::proportional(12.5), p.ink);
                if resp.clicked() {
                    if panel == Panel::Preferences {
                        self.open_prefs(self.prefs_tab);
                    } else {
                        self.panel = panel;
                    }
                }
                y += 96.0;
            }
            self.sidebar_version(ui, r);
        });

        egui::Panel::bottom("status").exact_size(30.0).frame(egui::Frame::NONE).show(ui, |ui| {
            let r = ui.max_rect();
            theme::gradient(ui.painter(), r, 0.0, p.panel, p.title_top);
            ui.painter().line_segment([r.left_top(), r.right_top()], Stroke::new(1.0, p.border));
            let mut row = ui.new_child(UiBuilder::new().max_rect(r.shrink2(vec2(10.0, 4.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
            if self.busy {
                row.spinner();
            }
            row.add(egui::Label::new(egui::RichText::new(&self.status).color(p.ink)).truncate());
        });

        egui::CentralPanel::default().frame(egui::Frame::new().fill(p.bg).inner_margin(14.0)).show(ui, |ui| match self.panel {
            Panel::Rename => self.rename_panel(ui, ctx),
            Panel::Episodes => self.episodes_panel(ui, ctx),
            Panel::Preferences => self.preferences_panel(ui),
        });

        if self.history_open {
            let mut open = true;
            let mut undo = false;
            egui::Window::new("Rename History").open(&mut open).default_size([640.0, 420.0]).show(ctx, |ui| {
                if ui.add_enabled(!self.history.is_empty(), egui::Button::new("↶ Undo the last rename")).clicked() {
                    undo = true;
                }
                ui.separator();
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for b in self.history.iter().rev() {
                        egui::CollapsingHeader::new(format!("{}   ({} operation(s))", b.time, b.ops.len())).id_salt(b.id).show(ui, |ui| {
                            for op in &b.ops {
                                ui.label(egui::RichText::new(format!("{}:  {}  →  {}", op.action, op.src, op.dst)).small());
                            }
                        });
                    }
                    if self.history.is_empty() {
                        ui.weak("Nothing renamed yet.");
                    }
                });
            });
            if undo {
                self.undo();
            }
            self.history_open = open;
        }

        if self.plan.is_some() {
            self.plan_window(ctx);
        }

        if self.updates.open {
            self.update_window(ctx);
        }

        if self.preset_open {
            let mut open = true;
            let mut save = false;
            egui::Window::new("Save Preset").open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Name");
                    ui.text_edit_singleline(&mut self.preset_name);
                });
                egui::ComboBox::from_label("Data source").selected_text(Mode::from_id(&self.preset_source).label()).show_ui(ui, |ui| {
                    for m in [Mode::Auto, Mode::Lookup(Source::TvMaze), Mode::Lookup(Source::TmdbTv), Mode::Lookup(Source::Tvdb), Mode::Lookup(Source::TmdbMovies)] {
                        ui.selectable_value(&mut self.preset_source, m.id().to_string(), m.label());
                    }
                });
                let movie = self.preset_source == "tmdb_movie";
                ui.label(egui::RichText::new(format!("Format: {}", if movie { &self.cfg.movie_format } else { &self.cfg.tv_format })).monospace());
                if ui.add_enabled(!self.preset_name.trim().is_empty(), egui::Button::new("Save")).clicked() {
                    save = true;
                }
            });
            if save {
                let movie = self.preset_source == "tmdb_movie";
                self.cfg.presets.push(Preset {
                    name: self.preset_name.trim().into(),
                    source: self.preset_source.clone(),
                    format: if movie { self.cfg.movie_format.clone() } else { self.cfg.tv_format.clone() },
                });
                self.prefs.presets = self.cfg.presets.clone();
                self.save_cfg();
                open = false;
            }
            self.preset_open = open;
        }

        if let Some((path, frames)) = &mut self.shot {
            *frames += 1;
            ctx.request_repaint();
            if *frames == 120 {
                let (path, c) = (path.clone(), ctx.clone());
                ctx.request_screenshot(move |image| {
                    if let Err(e) = save_png(&path, &image) {
                        eprintln!("screenshot failed: {e}");
                    }
                    c.send_viewport_cmd(egui::ViewportCommand::Close);
                });
            }
        }
    }
}

fn save_png(path: &Path, img: &egui::ColorImage) -> Result<(), String> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), img.size[0] as u32, img.size[1] as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let bytes: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_array()).collect();
    enc.write_header().and_then(|mut w| w.write_image_data(&bytes)).map_err(|e| e.to_string())
}

/// The Dock picture for runs outside the .app bundle; `None` inside the bundle, where macOS shows
/// the layered icon itself (light, dark, clear, tinted).
#[cfg(target_os = "macos")]
fn mac_dock_icon() -> Option<egui::IconData> {
    let exe = std::env::current_exe().ok()?;
    if exe.to_string_lossy().contains(".app/Contents/MacOS/") {
        return None;
    }
    let dark = std::process::Command::new("defaults")
        .args(["read", "-g", "AppleInterfaceStyle"])
        .output()
        .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).trim().eq_ignore_ascii_case("dark"));
    let bytes: &[u8] = if dark { include_bytes!("../assets/dock-dark.png") } else { include_bytes!("../assets/dock-light.png") };
    decode_png(bytes)
}

#[cfg(target_os = "macos")]
fn decode_png(bytes: &[u8]) -> Option<egui::IconData> {
    let mut dec = png::Decoder::new(std::io::Cursor::new(bytes));
    dec.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
    let mut reader = dec.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    buf.truncate(info.buffer_size());
    let rgba = match info.color_type {
        png::ColorType::Rgba => buf,
        png::ColorType::GrayscaleAlpha => buf.chunks(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        _ => return None,
    };
    Some(egui::IconData { rgba, width: info.width, height: info.height })
}

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().collect();
    // The Windows installer reading or filling in the settings: no window.
    if let Some(code) = setup::run(&args) {
        std::process::exit(code);
    }
    let shot = args.iter().position(|a| a == "--screenshot").and_then(|i| args.get(i + 1)).map(PathBuf::from);
    // Set by the version this one replaced, so the status bar can say the update worked.
    let updated_from = args.iter().position(|a| a == "--updated-from").and_then(|i| args.get(i + 1)).cloned();
    let mut vp = egui::ViewportBuilder::default().with_inner_size([1120.0, 700.0]).with_min_inner_size([860.0, 520.0]).with_title(APP_NAME);
    // On a Mac the Dock shows the app's own layered icon (light, dark, clear, tinted); an empty
    // icon here stops the window library from painting a fixed picture over it.
    // Started outside the .app (from a terminal, a build folder or Craft Anything) there is no bundle
    // icon, and macOS would show its plain "exec" icon, so the Dock gets a picture of the same logo,
    // light or dark to match the system.
    #[cfg(target_os = "macos")]
    {
        vp = vp.with_icon(mac_dock_icon().unwrap_or_default());
    }
    #[cfg(not(target_os = "macos"))]
    if let Some((w, h, rgba)) = decode_ico(ICON_ICO) {
        vp = vp.with_icon(egui::IconData { rgba, width: w, height: h });
    }
    if shot.is_some() {
        vp = vp.with_active(false);
        #[cfg(windows)]
        {
            vp = vp.with_window_level(egui::WindowLevel::AlwaysOnBottom);
        }
    }
    #[allow(unused_mut)]
    let mut opts = eframe::NativeOptions { viewport: vp, run_and_return: false, ..Default::default() };
    // On a Mac, a screenshot run must not pull the window in front of what the person is doing.
    #[cfg(target_os = "macos")]
    if shot.is_some() {
        opts.event_loop_builder = Some(Box::new(|b| {
            use winit::platform::macos::EventLoopBuilderExtMacOS;
            b.with_activate_ignoring_other_apps(false);
        }));
    }
    // Some Intel Vulkan drivers crash at start (igvk64.dll), so Windows draws with DirectX 12, with GL as
    // a fallback. Setting WGPU_BACKEND still picks the backend by hand.
    #[cfg(windows)]
    if eframe::wgpu::Backends::from_env().is_none() {
        use eframe::egui_wgpu::{WgpuSetup, WgpuSetupCreateNew};
        use eframe::wgpu;
        let mut setup = WgpuSetupCreateNew::without_display_handle();
        setup.instance_descriptor.backends = wgpu::Backends::DX12 | wgpu::Backends::GL;
        setup.native_adapter_selector = Some(Arc::new(|adapters: &[wgpu::Adapter], surface: Option<&wgpu::Surface<'_>>| {
            let usable: Vec<&wgpu::Adapter> =
                adapters.iter().filter(|a| surface.is_none_or(|s| a.is_surface_supported(s))).collect();
            usable
                .iter()
                .find(|a| a.get_info().backend == wgpu::Backend::Dx12)
                .or_else(|| usable.first())
                .map(|a| (*a).clone())
                .ok_or_else(|| "No graphics adapter can draw this window.".to_string())
        }));
        opts.wgpu_options.wgpu_setup = WgpuSetup::CreateNew(setup);
    }
    let result = eframe::run_native(APP_NAME, opts, Box::new(move |cc| Ok(Box::new(App::new(cc, shot, updated_from)))));
    // The launcher's start-up error box (resource 101, sub_401ed0); without a console the error would vanish.
    if let Err(e) = &result {
        rfd::MessageDialog::new()
            .set_title(APP_NAME)
            .set_description(format!("An error occurred while starting the application.\n\n{e}"))
            .set_level(rfd::MessageLevel::Error)
            .show();
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Outside a .app (tests run from target/) the Dock gets the logo picture, not macOS's "exec" icon.
    #[cfg(target_os = "macos")]
    #[test]
    fn dock_icon_outside_bundle() {
        let icon = mac_dock_icon().expect("dock icon");
        assert_eq!((icon.width, icon.height), (512, 512));
        assert_eq!(icon.rgba.len(), 512 * 512 * 4);
        assert!(icon.rgba.chunks(4).any(|p| p[3] == 255), "picture is not blank");
    }

    #[test]
    fn icon_decodes() {
        let (w, h, rgba) = decode_ico(ICON_ICO).expect("Media Renamer icon");
        assert_eq!((w, h, rgba.len()), (256, 256, 256 * 256 * 4));
    }

    #[test]
    fn rename_and_undo_round_trip() {
        let dir = std::env::temp_dir().join(format!("mr2-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("a.mkv"), dir.join("Show - S01E01 - Pilot.mkv"));
        std::fs::write(&a, b"x").unwrap();
        std::fs::write(dir.join("a.nfo"), b"s").unwrap();
        let side = transfer::sidecars(&a, true, &[]);
        transfer::apply_action("move", &a, &b, &mut |_, _| {}).unwrap();
        assert!(b.exists() && !a.exists());
        assert_eq!(side.len(), 1);
        assert_eq!(side[0].1, ".nfo");
        transfer::undo_action("move", &a, &b).unwrap();
        assert!(a.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn mode_ids_round_trip() {
        for m in [Mode::Auto, Mode::Lookup(Source::TvMaze), Mode::Lookup(Source::TmdbTv), Mode::Lookup(Source::Tvdb), Mode::Lookup(Source::TmdbMovies)] {
            assert_eq!(Mode::from_id(m.id()), m);
        }
    }

    // Needs the internet: cargo test -- --ignored
    #[test]
    #[ignore]
    fn autodetect_match() {
        let files = [PathBuf::from("Breaking.Bad.S01E01.720p.mkv"), "the.office.us.2x03.avi".into()];
        let cfg = Config { cache_days: 0, ..Config::default() };
        let (names, status) = match_files(&files, Mode::Auto, &cfg);
        println!("{names:?} {status}");
        assert_eq!(names[0].as_ref().map(|n| n.text.as_str()), Some("Breaking Bad - S01E01 - Pilot"));
    }
}
