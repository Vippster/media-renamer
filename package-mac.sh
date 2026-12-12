#!/bin/sh
# Builds "Media Renamer 2.0.app" (one app for Apple-chip and Intel Macs) and a .dmg to share it.
# Run from anywhere: sh app/package-mac.sh
set -e
cd "$(dirname "$0")"
export PATH="$HOME/.cargo/bin:$PATH"

NAME="Media Renamer 2.0"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
OUT="dist/mac"
APP="$OUT/$NAME.app"

rustup target add aarch64-apple-darwin x86_64-apple-darwin >/dev/null 2>&1 || true
cargo build --release --target aarch64-apple-darwin
cargo build --release --target x86_64-apple-darwin

rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
lipo -create -output "$APP/Contents/MacOS/MediaRenamer2" \
  target/aarch64-apple-darwin/release/MediaRenamer2 \
  target/x86_64-apple-darwin/release/MediaRenamer2

# App icon: the layered Icon Composer icon (assets/AppIcon.icon) compiles to Assets.car, which macOS
# shows in light, dark, clear and tinted looks, plus AppIcon.icns for older macOS versions.
TMP="$(mktemp -d)"
if xcrun actool assets/AppIcon.icon --compile "$APP/Contents/Resources" \
    --output-partial-info-plist "$TMP/icon.plist" --app-icon AppIcon --include-all-app-icons \
    --target-device mac --minimum-deployment-target 11.0 --platform macosx \
    --errors --output-format human-readable-text >/dev/null; then
  :
else
  # No Xcode here: fall back to a fixed icon made from the Windows icon.
  echo "actool unavailable; using the fixed icon"
  sips -s format png assets/icon.ico --out "$TMP/icon.png" >/dev/null
  ICONSET="$TMP/AppIcon.iconset"
  mkdir -p "$ICONSET"
  for s in 16 32 128 256 512; do
    sips -z $s $s "$TMP/icon.png" --out "$ICONSET/icon_${s}x${s}.png" >/dev/null
    d=$((s * 2))
    sips -z $d $d "$TMP/icon.png" --out "$ICONSET/icon_${s}x${s}@2x.png" >/dev/null
  done
  iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/AppIcon.icns"
fi
rm -rf "$TMP"

cat > "$APP/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>$NAME</string>
  <key>CFBundleDisplayName</key><string>$NAME</string>
  <key>CFBundleIdentifier</key><string>app.mediarenamer2</string>
  <key>CFBundleExecutable</key><string>MediaRenamer2</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>CFBundleIconName</key><string>AppIcon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleVersion</key><string>$VERSION</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.utilities</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSSupportsAutomaticGraphicsSwitching</key><true/>
</dict>
</plist>
EOF

# Ad-hoc signature so Apple-chip Macs will start it (not notarized).
codesign --force --deep --sign - "$APP"

# Tell Finder and the Dock the icon changed, so they don't keep showing an old cached picture.
touch "$APP"
LSREG=/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister
[ -x "$LSREG" ] && "$LSREG" -f "$APP" || true

# Disk image with the app and a shortcut to Applications.
DMG="$OUT/$NAME.dmg"
STAGE="$(mktemp -d)"
cp -R "$APP" "$STAGE/"
ln -s /Applications "$STAGE/Applications"
rm -f "$DMG"
hdiutil create -volname "$NAME" -srcfolder "$STAGE" -ov -format UDZO "$DMG" >/dev/null
rm -rf "$STAGE"

echo "Built: $APP"
echo "Built: $DMG"
