#!/bin/sh
set -eu
umask 022
destination=${1:?Pass a persistent model cache directory}
manifest=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)/tinyasr.sha256
revision=d3834d1ef2eaee087522bed93b2a01e93cf98518
mkdir -p "$destination"
if [ -e "$destination/tinyasr" ]; then
    while read -r digest name; do
        if [ -e "$destination/tinyasr/$name.tafrigh.json" ]; then
            echo "TinyASR requires an immutable cache. Use a fresh directory." >&2
            exit 1
        fi
    done < "$manifest"
    (cd "$destination/tinyasr" && sha256sum --check --strict "$manifest")
else
    staging=$(mktemp -d "$destination/.tinyasr-XXXXXX")
    trap 'rm -rf "$staging"' EXIT
    trap 'exit 1' HUP INT TERM
    while read -r digest name; do
        curl --fail --location --silent --show-error --retry 3 --connect-timeout 30 --max-time 900 --max-filesize 32000000 \
            "https://raw.githubusercontent.com/dkaraush/tinyasr/$revision/models/$name" -o "$staging/$name"
    done < "$manifest"
    (cd "$staging" && sha256sum --check --strict "$manifest")
    chmod 755 "$staging"
    mv -T "$staging" "$destination/tinyasr"
fi
