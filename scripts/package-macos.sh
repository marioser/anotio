#!/bin/bash
# Builds dist/Anotio.app for this Mac's processor, or one universal app for the Rust targets in TARGETS.
# Signs with SIGN_ID, or ad hoc when it is not set.
set -euo pipefail
cd "$(dirname "$0")/.."
# The oldest macOS the app runs on. The C code of the encoder has to be built for it too.
export MACOSX_DEPLOYMENT_TARGET=14.6
if [ -z "${TARGETS:-}" ]; then
  cargo build --release --locked
else
  binaries=()
  for target in $TARGETS; do
    cargo build --release --locked --target "$target"
    binaries+=("target/$target/release/anotio")
  done
  # Left where a single-processor build leaves it. Removed first: cargo hard-links that file.
  mkdir -p target/release && rm -f target/release/anotio
  lipo -create "${binaries[@]}" -output target/release/anotio
fi
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
app=dist/Anotio.app
rm -rf "$app"; mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp assets/anotio.icns LICENSE THIRD-PARTY-LICENSES.md "$app/Contents/Resources/"
cp target/release/anotio "$app/Contents/MacOS/Anotio"
cat > "$app/Contents/Info.plist" <<P
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>Anotio</string>
<key>CFBundleDisplayName</key><string>Anotio</string>
<key>CFBundleIdentifier</key><string>io.github.marioser.anotio</string>
<key>CFBundleExecutable</key><string>Anotio</string>
<key>CFBundleIconFile</key><string>anotio</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>CFBundleVersion</key><string>$version</string>
<key>CFBundleDevelopmentRegion</key><string>es</string>
<key>LSMinimumSystemVersion</key><string>$MACOSX_DEPLOYMENT_TARGET</string>
<key>LSUIElement</key><true/>
<key>NSMicrophoneUsageDescription</key><string>Anotio graba tu voz en las reuniones cuando tú inicias la grabación.</string>
<key>NSAudioCaptureUsageDescription</key><string>Anotio graba las voces de los demás participantes, que suenan en este equipo.</string>
</dict></plist>
P
codesign --force --sign "${SIGN_ID:--}" "$app"
du -sh "$app"
