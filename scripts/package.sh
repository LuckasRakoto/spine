#!/usr/bin/env bash
# Build a release and assemble a portable folder in dist/:
#
#   dist/Spine/
#     Spine.app        (macOS)  or  spine[.exe]
#     portable.txt             keeps preferences in ./spine-data
#     tex/                     optional: put a portable TeX distribution here
#
# Copy the whole folder (plus your thesis folder) to a USB stick and it runs
# on another machine of the same OS without installing anything.
#
# SPINE_SKIP_BUILD=1 packages the binary already in target/release (the
# release workflow builds it itself, e.g. as a universal macOS binary).
set -euo pipefail

cd "$(dirname "$0")/.."
if [ -z "${SPINE_SKIP_BUILD:-}" ]; then
  cargo build --release
fi

name="spine"
out="dist/Spine"
rm -rf "$out"
mkdir -p "$out/tex"

case "$(uname -s)" in
  Darwin)
    app="$out/Spine.app"
    mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
    cp "target/release/$name" "$app/Contents/MacOS/$name"
    cp assets/icon/spine.icns "$app/Contents/Resources/spine.icns"
    version="$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)"
    cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Spine</string>
  <key>CFBundleDisplayName</key><string>Spine</string>
  <key>CFBundleExecutable</key><string>$name</string>
  <key>CFBundleIdentifier</key><string>local.spine</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleIconFile</key><string>spine</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST
    ;;
  MINGW*|MSYS*|CYGWIN*)
    cp "target/release/$name.exe" "$out/"
    ;;
  *)
    cp "target/release/$name" "$out/"
    ;;
esac

cat > "$out/portable.txt" <<'TXT'
This file switches Spine to portable mode: preferences are stored in
the "spine-data" folder next to it instead of your user profile.
Delete this file to use the normal per-user location.
TXT

cat > "$out/tex/README.txt" <<'TXT'
Optional: put a portable TeX distribution here to compile on machines that
have no TeX installed. Spine looks for binaries in tex/bin and in
tex/bin/<platform> (the TeX Live / TinyTeX layout), before the system TeX.

  TinyTeX:  download the TinyTeX archive for your OS (while online), unpack it
            and move its contents here so that tex/bin/<platform>/pdflatex
            exists. Install the packages your thesis needs with
            tex/bin/<platform>/tlmgr install <package> before going offline.
  Tectonic: put the tectonic binary in tex/bin and run one compile while
            online so its package cache is filled; afterwards enable
            "only use cached packages" in Settings.

If this folder stays empty, the system TeX (MacTeX, TeX Live, MiKTeX) is used.
TXT

echo "Portable build ready in $out"
du -sh "$out"
