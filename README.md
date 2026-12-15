# Media Renamer 2.0

Media Renamer gives your movie and TV files clean, consistent names. Drop in your videos, press **Match** to look each one up online, check the new names, then press **Rename**. It can also sort the renamed files into your library folders.

It's a small native desktop app written in Rust, for Windows, Mac and Linux.

![Media Renamer 2.0 on Windows, with episodes matched and ready to rename](shots/windows-matched.jpg)

## Download

**[Download the latest release](https://github.com/Vippster/media-renamer/releases/latest)**

- **Windows:** download `MediaRenamer2-Setup.exe` and run it. Setup installs Media Renamer in Program Files (Windows asks for admin) and adds it to the Start menu. Your settings stay in your own folder. It also asks where your library folders are (Movies, Animated Movies, TV Shows and so on) and for your TheMovieDB and TheTVDB keys. Both are optional and can be set later in Preferences. Running Setup again over an installed copy shows your current folders and keys, and keeps the rest of your settings.

  Prefer no installer? Download `MediaRenamer2.exe` instead. It's a single program you can keep anywhere.
- **Mac:** download `MediaRenamer2-mac.dmg`, open it, and drag **Media Renamer 2.0** into Applications. One app runs on both Apple-chip and Intel Macs, on macOS 11 or later.
- **Linux (64-bit x86-64):** download `MediaRenamer2-linux-x86_64.tar.gz`, unpack it with `tar -xzf MediaRenamer2-linux-x86_64.tar.gz`, and run `./MediaRenamer2`. It needs a desktop session (X11 or Wayland). The file picker uses your desktop's file portal (`xdg-desktop-portal`), which most desktops include.

**First launch:**
- **Windows** may show a SmartScreen warning, because the program isn't code-signed. Click **More info**, then **Run anyway**.
- **Mac** may say the app can't be checked, because it isn't notarized by Apple. Right-click the app in Applications and choose **Open**, then **Open** again. If macOS still blocks it, go to **System Settings → Privacy & Security** and click **Open Anyway**. You only need to do this once.

To use TMDb or TheTVDB, add your own keys first: see [Setting up your TMDb and TheTVDB keys](#setting-up-your-tmdb-and-thetvdb-keys).

## What it does

- **Two lists side by side.** Original Files on the left, New Names on the right, so you can see every change before it happens.
- **Match.** Choose Episode, Movie, or Smart Mode, which works out whether each file is a TV episode or a movie.
- **Online lookups.**
  - **TVmaze** for TV, with no key needed.
  - **TheMovieDB (TMDb)** for movies and TV, using your own free key.
  - **TheTVDB** for TV, using your own key.
- **Name formats you can edit.** The defaults are:
  - Episodes: `{n} - {s00e00} - {t}`, which gives `Show - S01E02 - Title`.
  - Movies: `{n.colon(' - ')} ({y})`, which gives `Movie (2024)`.
  - Bindings: `n`, `t`, `s`, `e`, `s00e00`, `sxe`, `airdate`, `y`, `ny`. A `/` in a format makes folders.
- **Rename actions.** Move, Copy, Keeplink, Symlink, or Hardlink.
- **Sort into Library.** Puts each file in your Movies, Animated Movies, TV Shows, Animated TV, Anime, or Documentaries folder. It shows you the list before it moves anything.
- **Extra files follow their video**, if you want them to. This covers `.nfo` files and pictures such as posters.
- **MKV titles.** Optionally writes the title into MKV files with MKVToolNix's `mkvpropedit`.
- **Undo and history**, so you can reverse the last rename.
- **Presets** that save your favourite formats.
- **Themes.** Midnight, Dark, Forest, and Classic.
- **Updates itself.** When a new version is out, an **Update** button appears at the bottom left. See [Updates](#updates).

## Updates

From version 2.1.0, Media Renamer checks for a new version a few seconds after it starts. It asks GitHub for the newest release. Nothing is downloaded until you press **Update**, and nothing is shown when there's no internet.

- The version you have is at the bottom of the sidebar. Click it, or open **Preferences → Updates**, to check now or to turn the automatic check off.
- When there's a new version, an **Update** button appears above it. It shows what's new, then downloads that version for your computer from this project's releases. It only uses the download if it matches the checksum GitHub publishes for it.
- **Windows, installed with Setup:** Media Renamer downloads the new version's Setup (checked the same way) and runs it. Windows asks for admin once, then Setup replaces the program without asking anything else and starts Media Renamer again.
- **Windows (the single exe) and Linux:** Media Renamer puts the new version in place of the old one and starts again. If it isn't allowed to write to its own folder, it saves the new version to your Downloads folder and tells you where.
- **Mac:** the new version's disk image is saved to Downloads and opened. Drag Media Renamer 2.0 into Applications and choose **Replace**.

Your settings, presets and rename history are kept. If you have 2.0.0, download 2.1.0 once by hand. Updates after that come through the app.

## Setting up your TMDb and TheTVDB keys

TVmaze works straight away. TMDb and TheTVDB need a key of your own:

1. **TheMovieDB.** Get a free key at [themoviedb.org/settings/api](https://www.themoviedb.org/settings/api). Either the v3 API key or the v4 read access token works.
2. **TheTVDB.** Get a key at [thetvdb.com/api-information](https://thetvdb.com/api-information). If your key needs a subscriber PIN, you'll get that there too.
3. In Media Renamer, open **Preferences** and paste them into:
   - **TheMovieDB API key**
   - **TheTVDB API key**
   - **TheTVDB subscriber PIN**, only if your key needs one

Sources without a key are marked "(needs API key)" and are skipped until you add one.

Your keys are saved only in your own settings file, never in this repository:

- **Windows:** `%APPDATA%\MediaRenamer2\config.json`
- **Mac:** `~/Library/Application Support/MediaRenamer2/config.json`
- **Linux:** `~/.config/MediaRenamer2/config.json`, or under `$XDG_CONFIG_HOME` if that's set

On first run, settings from Media Renamer 1 are copied across if they exist. Never commit your `config.json` or paste your keys into an issue.

## Building from source on Windows

You only need this if you want to change the code. Otherwise, use the [download](#download).

1. Install Rust from [rustup.rs](https://rustup.rs). The repo uses the 2024 edition, so you need a recent stable toolchain.
2. Open a terminal in the repo folder.
3. Build and start it:

   ```
   cargo run --release
   ```

   Or build only:

   ```
   cargo build --release
   ```

   The program is `target\release\MediaRenamer2.exe`, with the app icon built in. It's a single exe, so you can copy it anywhere.

4. *(Optional)* To build the installer too, install [Inno Setup](https://jrsoftware.org/isdl.php) 6.7 or newer and run:

   ```
   powershell -ExecutionPolicy Bypass -File installer\build-setup.ps1
   ```

   It builds the program and puts `MediaRenamer2.exe` and `MediaRenamer2-Setup.exe` in `dist\`, using the version in `Cargo.toml`. The installer's pictures come from `installer\make-images.py`.

5. *(Optional)* Install [MKVToolNix](https://mkvtoolnix.download/) so Media Renamer can write MKV titles. It looks for `mkvpropedit.exe` in the standard MKVToolNix install folder, then on your PATH.

## Building on a Mac

You only need this if you want to change the code. Otherwise, use the [download](#download).

```
sh package-mac.sh
```

This builds one app for both Apple-chip and Intel Macs, **Media Renamer 2.0.app**, plus a `.dmg` for sharing, in `dist/mac`. For MKV titles, install MKVToolNix, for example with `brew install mkvtoolnix`.

## Tests

```
cargo test
```

## How it works

[MECHANICS.md](MECHANICS.md) lists the rules the app follows and where each one came from. It covers file-name patterns, lookup services, the rename panel, and Smart Mode.

## Screenshots

These use sample file names.

**Match menu.** Choose a lookup source, Smart Mode, or the format and preference options:

![The Match menu](shots/windows-match-menu.jpg)

**After matching.** The original names are on the left and the new names on the right, before anything is renamed:

![Episodes matched with TVmaze](shots/windows-matched.jpg)

**Episodes.** Look up a show and see every episode with its air date. You can copy or save the list:

![The Episodes screen showing The Expanse](shots/windows-episodes.jpg)

**Preferences.** Edit the name format with a live preview, or click an example to use it:

![Preferences, TV Format tab](shots/windows-preferences.jpg)

**On a Mac.** The Rename screen at full size:

![Media Renamer on a Mac](shots/mac.png)
