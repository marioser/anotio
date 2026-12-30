#!/bin/bash
# Packs dist/Anotio.app, with a link to Applications, into dist/Anotio-<version>-macos-<arch>.dmg.
set -euo pipefail
cd "$(dirname "$0")/.."
app=dist/Anotio.app
[ -d "$app" ] || { echo "error: $app is missing, run scripts/package-macos.sh first" >&2; exit 1; }
for file in LICENSE THIRD-PARTY-LICENSES.md; do
  [ -n "$(find "$app" -name "$file")" ] || { echo "error: $file is not inside $app" >&2; exit 1; }
done
version=$(/usr/libexec/PlistBuddy -c 'Print CFBundleShortVersionString' "$app/Contents/Info.plist")
archs=$(lipo -archs "$app/Contents/MacOS/Anotio")
case "$archs" in *" "*) arch=universal ;; *) arch=$archs ;; esac
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
ditto "$app" "$stage/Anotio.app"
ln -s /Applications "$stage/Applications"
dmg=dist/Anotio-$version-macos-$arch.dmg
create() { hdiutil create -volname Anotio -srcfolder "$stage" -ov -format UDZO "$dmg"; }
# hdiutil fails now and then with "Resource busy" on hosted runners.
create || { sleep 10; create; }
ls -lh "$dmg"
