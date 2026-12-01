#!/bin/sh
set -eu
umask 022

cd "$(dirname "$0")/.."
root=$(pwd)
version=$(sed -n 's/^version = "\([^"]*\)"/\1/p' Cargo.toml)
arch=$(dpkg --print-architecture)
dist=${1:-"$root/dist"}
mkdir -p "$dist"
staging=$(mktemp -d)
trap 'rm -rf "$staging"' EXIT
chmod 755 "$staging"

cargo build --locked --release
install -Dm755 "${CARGO_TARGET_DIR:-target}/release/openwhispr" "$staging/usr/bin/openwhispr"
install -Dm644 LICENSE "$staging/usr/share/doc/openwhispr/copyright"
install -Dm644 assets/NotoSans-LICENSE.txt "$staging/usr/share/doc/openwhispr/NotoSans-LICENSE.txt"
mkdir -p "$staging/DEBIAN" "$staging/usr/share/applications"
cat > "$staging/DEBIAN/control" <<CONTROL
Package: openwhispr-rust
Version: $version
Architecture: $arch
Maintainer: longkunz <13834605+longkunz@users.noreply.github.com>
Depends: libasound2t64 | libasound2, libgl1, libegl1, libx11-6, libxkbcommon0
Section: sound
Priority: optional
Description: Đọc chính tả tiếng Việt qua VietASR
CONTROL
cat > "$staging/usr/share/applications/openwhispr-rust.desktop" <<'DESKTOP'
[Desktop Entry]
Type=Application
Name=OpenWhispr
Comment=Đọc chính tả tiếng Việt
Exec=openwhispr
Icon=audio-input-microphone
Terminal=false
Categories=AudioVideo;Audio;
DESKTOP
dpkg-deb --root-owner-group --build "$staging" "$dist/openwhispr-rust_${version}_${arch}.deb"
