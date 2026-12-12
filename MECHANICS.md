# How the original works (and what SmallBot keeps)

The target `filebot.launcher.exe` (x86 PE, 47 KB) was decompiled with Ghidra. It is a **Launch4j** stub: it holds no movie, TV or renaming code. It finds Java and starts **FileBot.jar** (Java 8, 2017), and every lookup and rename rule lives in that jar. Those were read from its bytecode (class.method given as the source).

## 1. The launcher (native code, Ghidra)
| Rule | Value | Function / resource |
|---|---|---|
| Entry / WinMain | runs config, then waits for Java; exit code 1 on error, 2 when an instance already runs | sub_4013b0 |
| Main configuration | reads RT_RCDATA settings, sets working dir, finds Java, adds `<jre>\bin` to Path, builds the java command line (max 32768 chars) | sub_405d30 |
| Program started | `FileBot.jar` | RCDATA 14 |
| Minimum Java version | `1.8.0` | RCDATA 2, parsed in sub_404740 (`_` suffix padded with `0`) |
| Java search order | value `1` → JRE keys first, then JDK keys (2/3 would prefer/require JDK) | RCDATA 18, sub_404740 |
| Registry keys searched | `SOFTWARE\JavaSoft\Java Runtime Environment`, `…\Java Development Kit`, then IBM's two keys | sub_404740 → sub_402cb0 |
| Runtime bits value | `32` | RCDATA 20, read in sub_405d30 |
| GUI vs console Java | `bin\javaw.exe` (GUI) unless the console flag is set | sub_405d30 |
| Single instance | only when a mutex name exists (RCDATA 23 + 101); FileBot sets none, so **several copies may run** | sub_405d30 (CreateMutexA, error 0xB7) |
| Already-running behaviour | finds window by title, ShowWindow(5), SetForegroundWindow, exit 2 | sub_4013b0 |
| Heap sizing | `max(MB, percent × free RAM)`; 32-bit cap 1024 MB; appends `-Xms`/`-Xmx<N>m` | sub_4033f0 (FileBot sets no heap resources) |
| Splash timeout | 1–900 s, else 60 s; polled every 100 ms (FileBot has no splash) | sub_4013b0 |
| Debug log | `--l4j-debug`, `--l4j-debug-all` or env `Launch4j=debug` → `launch4j.log` beside the exe | sub_401c30 |
| Start-up error box | message (RCDATA 101 "An error occurred while starting the application.") + blank line + system error text, in a MessageBox | sub_401ed0 |
| Runtime settings file | `filebot.launcher.l4j.ini`: data in `%APPDATA%\FileBot`, temp in `%APPDATA%\FileBot\tmp` | ini beside exe |

**What SmallBot takes from it:** the start-up error box (same message and layout, shown with a dialog when the window can't open); data in `%APPDATA%\SmallBot`; no single-instance lock (same as FileBot). Java search, heap sizing, splash and Path changes don't apply to a native Rust program.

## 2. Lookup services (FileBot.jar)
| Rule | Value | Source |
|---|---|---|
| TVmaze base URL | `http://api.tvmaze.com/` → now `https://api.tvmaze.com/` | TVMazeClient.getResource |
| TVmaze search | `search/shows?q=<name>`, first result used | TVMazeClient.fetchSearchResult |
| TVmaze episodes | `shows/<id>/episodes` | TVMazeClient.fetchSeriesData |
| TVmaze order / language | airdate order, English | TVMazeClient.vetoRequestParameter |
| TMDb host / version | `api.themoviedb.org`, API **3** (still current) | TMDbClient fields host, version |
| TMDb movie search | `search/movie?query=&year=` | TMDbClient.searchMovie |
| TMDb short query | under 3 characters → no search unless a year is given | TMDbClient.searchMovie(String,int,Locale,boolean) |
| TMDb result rules | results without a release date are dropped; empty title → original_title; year = first number of release_date | TMDbClient.lambda$searchMovie$0 |
| TMDb name/year split | `(.+)\b[(]?((?:19\|20)\d{2})[)]?$` | TMDbClient.getNameYearMatcher |
| TMDb flood limit | 35 requests per 10 s | TMDbClient.<clinit> FloodLimit(35, 10, SECONDS) |
| TMDb key | FileBot ships its own; SmallBot asks for the person's key (v3 key or v4 read token as Bearer) | estimated (policy) |
| TMDb TV | `search/tv`, `tv/<id>`, `tv/<id>/season/<n>` (FileBot had TMDbTVClient) | estimated endpoint set |
| TheTVDB / AniDB / OMDb / OpenSubtitles / AcoustID | left out of the smaller app (TheTVDB v2 used by FileBot is retired) | class list |

## 3. File-name rules (FileBot.jar)
| Rule | Value | Source |
|---|---|---|
| Episode patterns (order) | "Season N Episode M", `S01E02` (also S01.E02, S01EP02, S2024E01), `1x02`, `1.02` (not right after `yyyy.`) | SeasonEpisodeMatcher.<init> |
| Left out patterns | loose `102`, `01-02`, `1of3`, multi-episode ranges | simplification |
| Show name | text before the episode number, dots/underscores → spaces, [tags] removed | estimated (FileBot uses big release-info word lists) |
| Movie name | text before the last year (19xx/20xx), else before the first release tag (720p, BluRay, x264 …) | estimated |
| Illegal characters | `\ / : * ? " < > |`, control chars, trailing spaces and dots | FileUtilities.<clinit> ILLEGAL_CHARACTERS |
| Episode format default | `{n} - {s00e00} - {t}` | FormatDialog.properties episode.example[0] |
| Movie format default | `{n.colon(' - ')} ({y})` (original adds `{' CD'+pi}{subt}`) | FormatDialog.properties movie.example[0] |
| Extension | original extension is kept | estimated |
| Pattern bindings | n, t, s, e, s00e00, sxe, airdate, y, ny; methods colon, space, lower, upper, pad; `'text'+name`; `/` makes folders | subset of FileBot's format engine |
| Format examples (Edit Format) | episode.example[0..4], movie.example[0], [3] (`{ny}/{ny}`), [2] simplified to `{n.space('.')}.{y}` | FormatDialog.properties |

## 4. Rename panel and Smart Mode (FileBot.jar)
| Rule | Value | Source |
|---|---|---|
| Two lists | "Original Files" and "New Names", one shared selection, scroll together | RenamePanel.<init> (shared DefaultEventSelectionModel, ScrollPaneSynchronizer) |
| Remove rows | "Exclude Selected Items" (Delete key in SmallBot) | RenamePanel.<init> |
| Middle buttons | Match and Rename, icon above text (vertical BOTTOM, horizontal CENTER) | RenamePanel.<init> setVerticalTextPosition(3) |
| Match menu | "Fetch & Match Data": Episode Mode (sources) · Movie Mode (sources) · Music Mode · Smart Mode: **Autodetect** · Options: Edit Format, Preferences | RenamePanel.createFetchPopup |
| Folder hints | parent folder matching `TV.Shows\|TV.Series\|Season.[0-9]+` → episode; `Movies` → movie | AutoDetection.<clinit> SERIES_PATTERN, MOVIE_PATTERN (placement before the rules: inferred) |
| Score rules | rules add (series, movie) points in order; first time series ≥ 1 and movie ≤ −1 → episode, movie ≥ 1 and series ≤ −1 → movie | AutoDetection$Rules.apply |
| Rule weights used | containsMovieYear (−1, 0) · containsEpisodeNumbers (+5, −1) · commonNumberPattern (+5, −1, ≥ 10 number groups in the folder) · hasImdbId (−1, +1) · nonNumberName (−1, +1) | AutoDetection$Rules.apply weights; rule↔method pairing follows declaration order (inferred) |
| Year rule | `\D(?:19\|20)\d{2}\D`, year ≥ 1950 | AutoDetection YEAR, Rules.containsMovieYear |
| Number groups | `\b\d{1,3}\b` per video file in the folder, distinct sets counted | AutoDetection EPISODE_NUMBERS, Rules.commonNumberPattern |
| Non-number name | `^[\p{L}\p{Space}\p{Punct}]+$` | AutoDetection NON_NUMBER_NAME |
| Left out rules | the 9 rules that compare with a looked-up movie or show name (equalsMovieName, exactMovieMatch, similarNameYear …) | need an online lookup first |
| Undecided files | episode if it has an episode number, else movie | estimated |
| Smart Mode sources | episodes → TVmaze, movies → TheMovieDB | choice for this rebuild |

## 5. Media Renamer 2.0 additions (round 4)
| Rule | Value | Source |
|---|---|---|
| List toolbars | Original Files: Align Down, Align Up, Exclude Selected Items, Load (Select Folders / Select Files), Clear All, Open History, Presets (+ Undo from Media Renamer 1). New Names: Align Down, Align Up, Load, Fetch Data, Settings | RenameList.<init>, RenamePanel.<init> |
| Rename Options menu | Extension: Preserve / Override · Action: Move, Copy, Keeplink, Symlink, Hardlink (also on Rename right-click) | RenamePanel.createSettingsPopup |
| Episodes screen | source, name, season (All Seasons / Season N), sort order, language, Find; "Search Results" with a History tab (TV Series, Number of Episodes, Duration) and one tab per search | AbstractSearchPanel.<init>, EpisodeListPanel.<init> |
| Settings | TV/Movie format, TMDb key, TVDB key + PIN, TV lookup order (first confident match wins), auto-accept threshold 0.85, action, output folder, rename sidecars, match immediately, write MKV title, cache days 7, language, theme | Media Renamer 1 config.pyc / gui.pyc, its config.json |
| Settings file | %APPDATA%\MediaRenamer2\config.json, same keys as Media Renamer 1; taken over from %APPDATA%\MediaRenamer\config.json on first run | config.pyc |
| Themes | Midnight (default), Dark, Forest, Classic colours from Media Renamer 1 theme.pyc (some dark/forest button shades estimated) | theme.pyc constants |
| Confidence | Dice similarity of found title vs file title; below the threshold = amber, skipped until accepted | estimated (Media Renamer 1's matcher not decoded) |
| TheTVDB | API v4: POST /login (apikey, pin), /search?type=series, /series/{id}/episodes/default | current TheTVDB v4 API |
| Icon | Media Renamer 1 assets/icon.ico (256×256) for the window and the .exe | person's own app |

## 6. Sort into Library (round 5)
| Rule | Value | Source |
|---|---|---|
| Categories | Movies, Animated Movies, TV Shows, Animated TV, Anime, Documentaries, each pointed at a folder (e.g. a NAS share); blank = not used | person's request |
| Fallbacks | anime TV → Anime → Animated TV → TV Shows; animated TV → Animated TV → TV Shows; animated movie → Animated Movies → Movies; documentary → Documentaries → TV Shows / Movies | choice for this rebuild |
| Animated / anime / documentary | TVmaze `type` Animation / Documentary, genre Anime (or Animation in Japanese); TheMovieDB genre 16 Animation, 99 Documentary, Animation + Japanese = anime; TheTVDB `genres` when the search gives them | TVmaze, TMDb, TVDB API fields |
| Folders | TV: `Show/Season 01/file` (season folders optional), movies: `Title (Year)/file` (optional); a format that already contains `/` is used as is under the category folder | Plex / Jellyfin naming |
| Existing folders | reused when the name matches ignoring case, punctuation, `&`/and, a trailing year and [tags]; season folders `Season 1`, `Season 01`, `S01`, `Series 1`, `Specials` (season 0) | estimated |
| Confirmation | Rename opens a list of every file, its category (changeable) and destination; nothing moves until "Move N file(s)" | person's request |
| New TV show folders | listed separately; each can be created, pointed at an existing folder, or skipped | person's request |
| Background | renames, moves and copies run on a worker thread with progress in the status bar; a failed cross-drive copy removes its partial file | NAS copies are slow |

## 7. Videos only, subtitles follow, faster moves (round 6)
| Rule | Value | Source |
|---|---|---|
| List | only video files are added (mkv, mp4, avi, m4v, mov, wmv, mpg, mpeg, ts, m2ts, webm, flv); anything else, `sample` clips and `Sample` folders are left out and counted in the status bar | person's request |
| Subtitles | srt, sub, idx, ass, ssa, vtt, sup, smi always follow their video: named like it (`Movie.en.srt`), in a `Subs`/`Subtitles` folder beside it (named like it, or in `Subs/<video name>/`), or any subtitle when the video is alone in its folder | person's request; common release layouts |
| Subtitle names | the part after the old name is kept (`.en.forced.srt`); others get a language code from the file name (`2_English.srt` → `.en.srt`), plus `.sdh` / `.forced`; clashes get `.2`, `.3` | Plex / Jellyfin subtitle naming |
| Other sidecars | .nfo, pictures and .txt follow only with "Also move .nfo files and pictures" on | setting kept from Media Renamer 1 |
| Copy | across drives: 8 MiB blocks, one thread reading while another writes, size reserved first, modified time kept, size checked before the original is removed; within one `\\server` Windows' own copy (the NAS copies it itself) | speed |
| Safety | never overwrites; a failed copy removes only the half file it made | — |
| Progress | status bar: file n of N, %, speed, done of total, time left | — |
| Title tag | when moving, written before the move, while the file is still local | speed |
| Responsiveness | destination checks and folder-reachable checks are cached instead of asked of the NAS on every redraw | speed |

## 8. Changes (round 7)
| Rule | Value | Source |
|---|---|---|
| Movie folders | movies go straight into their category folder; no folder is created for a movie, but an existing folder matching "Title (Year)" is used; the "own folder per movie" option is gone | person's request |
| Subtitles | no longer follow their video (replaces round 6's subtitle rules); only .nfo files and pictures named like the video follow, with that setting on | person's request |
