#!/bin/sh
# Installs (or updates) Spine on macOS or Linux:
#   curl -fsSL -H "Authorization: Bearer <token>" @BASE_URL@/install.sh | sh
# The server fills in the latest release when it sends this script.
set -eu

BASE="@BASE_URL@"
TOKEN="@TOKEN@"
VERSION="@VERSION@"

die() { echo "Spine installer: $*" >&2; exit 1; }
[ -n "$VERSION" ] || die "no release has been published yet."

case "$(uname -s)" in
  Darwin) FILE="@MAC_FILE@"; SUM="@MAC_SHA256@" ;;
  Linux)
    [ "$(uname -m)" = "x86_64" ] || die "only x86-64 Linux builds exist so far."
    FILE="@LINUX_FILE@"; SUM="@LINUX_SHA256@" ;;
  *) die "on Windows, use the PowerShell command instead." ;;
esac
[ -n "$FILE" ] || die "this release has no build for $(uname -s)."

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

echo "Downloading Spine ${VERSION}..."
curl -fL --progress-bar -H "Authorization: Bearer $TOKEN" -o "$tmp/spine.archive" "$BASE/$FILE"
if command -v shasum >/dev/null 2>&1; then
  got="$(shasum -a 256 "$tmp/spine.archive" | cut -d' ' -f1)"
else
  got="$(sha256sum "$tmp/spine.archive" | cut -d' ' -f1)"
fi
[ "$got" = "$SUM" ] || die "the download is damaged (checksum mismatch). Try again."
mkdir -p "$tmp/x"

case "$(uname -s)" in
  Darwin)
    ditto -x -k "$tmp/spine.archive" "$tmp/x"
    apps="/Applications"
    [ -w "$apps" ] || { apps="$HOME/Applications"; mkdir -p "$apps"; }
    dest="$apps/Spine.app"
    # Ask a running Spine to quit, so it saves its work first.
    if pgrep -x spine >/dev/null 2>&1; then
      echo "Closing Spine..."
      osascript -e 'tell application "Spine" to quit' >/dev/null 2>&1 || true
      i=0; while pgrep -x spine >/dev/null 2>&1 && [ $i -lt 20 ]; do sleep 0.5; i=$((i + 1)); done
      pgrep -x spine >/dev/null 2>&1 && die "Spine is still open. Quit it, then run this again."
    fi
    rm -rf "$dest.old"
    [ -e "$dest" ] && mv "$dest" "$dest.old"
    mv "$tmp/x/Spine/Spine.app" "$dest"
    rm -rf "$dest.old"
    xattr -dr com.apple.quarantine "$dest" 2>/dev/null || true
    echo "Installed Spine $VERSION in $apps."
    open "$dest"
    ;;
  Linux)
    tar -xzf "$tmp/spine.archive" -C "$tmp/x"
    dir="$HOME/.local/opt/spine"
    mkdir -p "$HOME/.local/opt" "$HOME/.local/bin" "$HOME/.local/share/applications" "$HOME/.local/share/icons/hicolor/256x256/apps"
    # An installed copy keeps its preferences in the usual place, not next to it.
    rm -f "$tmp/x/Spine/portable.txt"
    rm -rf "$dir.old"
    [ -e "$dir" ] && mv "$dir" "$dir.old"
    mv "$tmp/x/Spine" "$dir"
    rm -rf "$dir.old"
    ln -sf "$dir/spine" "$HOME/.local/bin/spine"
    curl -fsS -H "Authorization: Bearer $TOKEN" -o "$HOME/.local/share/icons/hicolor/256x256/apps/spine.png" "$BASE/icon.png" || true
    cat > "$HOME/.local/share/applications/spine.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Spine
Comment=Write, compile and organise a LaTeX thesis
Exec=$dir/spine %F
Icon=spine
Terminal=false
Categories=Office;Education;
EOF
    echo "Installed Spine $VERSION in $dir (command: spine)."
    case ":$PATH:" in *":$HOME/.local/bin:"*) ;; *) echo "Add ~/.local/bin to your PATH to start it with 'spine'." ;; esac
    ;;
esac
