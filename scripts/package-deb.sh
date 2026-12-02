#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
version="$(sed -n 's/^version = "\([^"]*\)"/\1/p' Cargo.toml | head -n 1)"
test -n "$version"
# Keep Debian prereleases below the matching final version.
deb_version="$(printf '%s' "$version" | sed 's/-rc\./~rc./')"
asset_version="$(printf '%s' "$version" | sed 's/-rc\./.rc./')"
test -x target/release/agent-v
mkdir -p dist
stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT HUP INT TERM
mkdir -p "$stage/DEBIAN" "$stage/usr/bin" "$stage/usr/lib/systemd/user" "$stage/usr/share/doc/agent-v" "$stage/usr/share/agent-v"
cat > "$stage/DEBIAN/control" <<EOF
Package: agent-v
Version: $deb_version
Architecture: amd64
Maintainer: Agent V contributors
Depends: libc6 (>= 2.39), ca-certificates, python3, python3-gi, gir1.2-gtk-3.0, xdg-utils
Section: utils
Priority: optional
Description: Personal Ubuntu health assistant
 Lightweight read-only Telegram health dashboard with optional GPT classification.
EOF
install -m755 target/release/agent-v "$stage/usr/bin/agent-v"
sed 's|ExecStart=%h/.local/bin/agent-v|ExecStart=/usr/bin/agent-v|' systemd/agent-v.service > "$stage/usr/lib/systemd/user/agent-v.service"
install -m644 config/telegram.env.example "$stage/usr/share/agent-v/telegram.env.example"
install -m644 README.md "$stage/usr/share/doc/agent-v/README.md"
install -m644 CHANGELOG.md "$stage/usr/share/doc/agent-v/CHANGELOG.md"
mkdir -p "$stage/usr/share/applications" "$stage/usr/share/icons/hicolor/scalable/apps"
install -m644 gui/gui.py "$stage/usr/share/agent-v/gui.py"
install -m644 gui/agent-v.desktop "$stage/usr/share/applications/agent-v.desktop"
install -m644 gui/agent-v.svg "$stage/usr/share/icons/hicolor/scalable/apps/agent-v.svg"
dpkg-deb --root-owner-group --build "$stage" "dist/agent-v_${asset_version}_amd64.deb"
