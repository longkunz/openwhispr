#!/bin/sh
set -eu

cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\([^"]*\)"/\1/p' Cargo.toml)
dist=${1:-"$PWD/dist"}
app="$dist/OpenWhispr.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cargo build --locked --release
install -m755 "${CARGO_TARGET_DIR:-target}/release/openwhispr" "$app/Contents/MacOS/openwhispr"
install -m644 LICENSE assets/NotoSans-LICENSE.txt "$app/Contents/Resources/"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key><string>openwhispr</string>
  <key>CFBundleIdentifier</key><string>dev.gehihi.openwhispr.rust</string>
  <key>CFBundleName</key><string>OpenWhispr</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>CFBundleDevelopmentRegion</key><string>vi</string>
  <key>NSMicrophoneUsageDescription</key><string>OpenWhispr cần micrô để chuyển lời nói tiếng Việt thành văn bản.</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST
codesign --force --sign - "$app"
ditto -c -k --keepParent "$app" "$dist/OpenWhispr-macOS-$(uname -m).zip"
