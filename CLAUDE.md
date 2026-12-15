# Media Renamer 2.0

## Versions and releases

- Every update to Media Renamer gets a new version number and its own new GitHub release. Never add new builds to an existing release.
- Versions are always `X.Y.Z` (for example 2.0.1 or 2.1.0). Never use date-style versions. Media Renamer keeps its own numbering, separate from Josh's other apps.
  - Z (2.0.0 → 2.0.1): fixes.
  - Y (2.0.1 → 2.1.0): new features.
  - X: big rebuilds.
- Every new version also gets a Windows installer, `MediaRenamer2-Setup.exe`, built from the same code. Build it locally with `installer\build-setup.ps1`, which needs Inno Setup 6.7 or newer. The release workflow builds it too and attaches it with the other files. The setup's script is `installer\MediaRenamer2.iss`. It installs into Program Files; an installed copy updates by downloading the release's `MediaRenamer2-Setup.exe` and running it with `/UPDATE`. `ISCC /DTestBuild` (or a test AppId) is for test installs, so they never touch Josh's real install.
- The version lives in one place: `version` in `Cargo.toml`. The Windows exe details and the Mac app's Info.plist both read it from there.
- To release:
  1. Bump `Cargo.toml`.
  2. Commit.
  3. Push a tag `vX.Y.Z` that matches the new version.
  4. `.github/workflows/release.yml` builds Windows (the program and its setup), Linux and Mac. It creates the release `Media Renamer X.Y.Z` with all four files.
- Changes to only the README, screenshots or the workflow don't change the app, so they don't need a new version.
