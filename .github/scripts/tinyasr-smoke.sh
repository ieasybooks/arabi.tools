#!/bin/sh
# The container test's Wit stub serves only token checks. Recognition must work offline.
set -eu
base=${1:-http://127.0.0.1:3000}
reservation=$(curl -fsS --max-time 10 -d model=tinyasr "$base/transcribe/jobs")
upload=$(printf '%s' "$reservation" | jq -er .upload)
reply=$(curl -fsS --max-time 20 -F model=tinyasr -F file=@src/app/samples/fajr.mp3 "$base$upload")
job=$(printf '%s' "$reply" | jq -er .next)
curl -fs --retry 60 --retry-delay 1 --retry-all-errors --retry-max-time 60 --max-time 10 "$base$job/transcript.txt" | grep -q 'صلاة الفجر'
curl -fsS --max-time 10 "$base$job/transcript.srt" | grep -q ' --> '
