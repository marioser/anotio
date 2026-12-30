#!/bin/bash
# Builds dist/Anotio-windows-x64.zip inside a container, from macOS or Linux.
set -euo pipefail
cd "$(dirname "$0")/.."
target=x86_64-pc-windows-gnu
docker run --rm -v "$PWD":/src:ro -v anotio-windows-target:/target -v anotio-windows-cargo:/usr/local/cargo/registry \
  -e CARGO_TARGET_DIR=/target -v "$PWD/dist":/out rust:1-bookworm bash -euc "
  apt-get update -qq && apt-get install -y -qq gcc-mingw-w64-x86-64 g++-mingw-w64-x86-64 zip >/dev/null
  rustup target add $target
  cp -r /src /build && cd /build && rm -rf target
  # The icon of the .exe and of its windows, linked in as resource 1.
  echo '1 ICON \"/build/assets/anotio.ico\"' > /tmp/anotio.rc
  x86_64-w64-mingw32-windres /tmp/anotio.rc -O coff -o /tmp/anotio-res.o
  RUSTFLAGS='-C link-arg=/tmp/anotio-res.o' cargo build --release --target $target
  mkdir -p /tmp/Anotio && cp /target/$target/release/anotio.exe /tmp/Anotio/Anotio.exe
  dll=\$(find /target/$target/release/build -name WebView2Loader.dll -path '*x64*' | head -1)
  cp \"\$dll\" /tmp/Anotio/
  cp /build/LICENSE /build/THIRD-PARTY-LICENSES.md /tmp/Anotio/
  cd /tmp && rm -f /out/Anotio-windows-x64.zip && zip -qr /out/Anotio-windows-x64.zip Anotio"
ls -la dist/Anotio-windows-x64.zip
