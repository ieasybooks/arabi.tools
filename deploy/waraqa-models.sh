#!/bin/sh
# Provision the exact pinned Waraqa v1 model artifacts; never run on a job request.
set -eu
umask 022
destination=${1:?Pass a persistent model cache directory}
script_directory=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
staging=
trap '[ -z "$staging" ] || rm -rf "$staging"' EXIT
trap 'exit 1' HUP INT TERM

V1_BYTES=24262301
V1_SHA=4b365feb518204c465543c94174d839234c07d3f00444d1ed9b7d963ee3b65d5
LINES_BYTES=4826590
LINES_SHA=6e58ad7b36ebe196f8dfabc26bb5a47e2dde247d8aba0c084149a00ef67af85e

verify() {
    file=$1
    bytes=$2
    sha=$3
    if [ ! -f "$file" ] || [ "$(wc -c < "$file")" -ne "$bytes" ] || ! printf '%s  %s\n' "$sha" "$file" | sha256sum --check --status; then
        printf 'Missing or invalid pinned model file: %s\nUse a fresh cache directory; existing files were not replaced.\n' "$file" >&2
        exit 1
    fi
}

verify_waraqa() {
    verify "$1/v1.onnx" "$V1_BYTES" "$V1_SHA"
    verify "$1/lines.onnx" "$LINES_BYTES" "$LINES_SHA"
}

mkdir -p "$destination/waraqa"
if [ -e "$destination/waraqa/v1" ]; then
    verify_waraqa "$destination/waraqa/v1"
else
    staging=$(mktemp -d "$destination/waraqa/.download-XXXXXX")
    curl --fail --location --silent --show-error --retry 3 --connect-timeout 30 --max-time 900 --max-filesize "$V1_BYTES" \
        https://huggingface.co/ieasybooks-org/waraqa/resolve/v1/models/v1.onnx -o "$staging/v1.onnx"
    curl --fail --location --silent --show-error --retry 3 --connect-timeout 30 --max-time 900 --max-filesize "$LINES_BYTES" \
        https://huggingface.co/ieasybooks-org/waraqa/resolve/v1/book/lines.onnx -o "$staging/lines.onnx"
    verify_waraqa "$staging"
    chmod 755 "$staging"
    mv -T "$staging" "$destination/waraqa/v1"
    staging=
fi

mkdir -p "$destination/waraqa-licenses"
cp -R "$script_directory/licenses/waraqa/." "$destination/waraqa-licenses/"
printf 'Verified Waraqa v1 models in %s\n' "$destination"
