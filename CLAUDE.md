# Media Renamer 2.0

## Versions and releases

- Every update to Media Renamer gets a new version number and its own new GitHub release. Never add new builds to an existing release.
- Versions are always `X.Y.Z` (for example 2.0.1 or 2.1.0). Never use date-style versions. Media Renamer keeps its own numbering, separate from Josh's other apps.
  - Z (2.0.0 → 2.0.1): fixes.
  - Y (2.0.1 → 2.1.0): new features.
  - X: big rebuilds.
- The version lives in one place: `version` in `Cargo.toml`. The Windows exe details and the Mac app's Info.plist both read it from there.
- To release:
  1. Bump `Cargo.toml`.
  2. Commit.
  3. Push a tag `vX.Y.Z` that matches the new version.
  4. `.github/workflows/release.yml` builds Windows, Linux and Mac and creates the release `Media Renamer X.Y.Z` with all three files.
- Changes to only the README, screenshots or the workflow don't change the app, so they don't need a new version.
