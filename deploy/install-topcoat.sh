#!/bin/sh
# Use the same CLI for local development, CI, and the container build.
set -eu
version=$(awk -F'"' '$2 == "cargo:topcoat-cli" {print $4}' mise.toml)
cargo install --locked --version "=${version:?missing Topcoat version in mise.toml}" topcoat-cli
