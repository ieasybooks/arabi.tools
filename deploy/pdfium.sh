#!/bin/sh
# Install the same pinned PDFium runtime as tahweel; no downloads during cargo builds.
set -eu
architecture=${1:?Pass amd64 or arm64}
destination=${2:?Pass an output directory}
case "$architecture" in
    amd64) asset=linux-x64; sha=d9a0530e58ba813240eb699ad47c1c699e4dd6f967941b4a76ca1e9e61f38d89 ;;
    arm64) asset=linux-arm64; sha=f45c3e58b3d1a478533ac19fd8a508e19c6bb847a98de6b320c0e51b14628971 ;;
    *) echo 'Unsupported PDFium architecture' >&2; exit 1 ;;
esac
mkdir -p "$destination"
archive=$(mktemp)
trap 'rm -f "$archive"' EXIT HUP INT TERM
curl --fail --location --silent --show-error --max-time 120 \
    "https://github.com/bblanchon/pdfium-binaries/releases/download/chromium/8206/pdfium-$asset.tgz" -o "$archive"
printf '%s  %s\n' "$sha" "$archive" | sha256sum --check --status
tar -xzf "$archive" -C "$destination" lib/libpdfium.so LICENSE licenses
