#!/bin/sh
# The container test's Wit stub serves only token checks. Recognition must work offline.
set -eu
base=${1:-http://127.0.0.1:3000}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

submit() {
    reservation=$(curl -fsS --retry 30 --retry-delay 1 --max-time 10 -d model=tinyasr "$base/transcribe/jobs")
    upload=$(printf '%s' "$reservation" | jq -er .upload)
    code=$(curl -sS --max-time 20 -o "$work/reply" -w '%{http_code}' -F model=tinyasr -F "file=@$1" "$base$upload")
    if [ "$code" != "$2" ]; then
        echo "Expected HTTP $2 for $1, got $code" >&2
        cat "$work/reply" >&2
        exit 1
    fi
    if [ "$code" = 200 ]; then
        job=$(jq -er .next "$work/reply")
        curl -fs --retry 60 --retry-delay 1 --retry-all-errors --retry-max-time 60 --max-time 10 \
            "$base$job/transcript.txt" -o "$work/transcript.txt"
    fi
}

submit src/app/samples/fajr.mp3 200
grep -q 'صلاة الفجر' "$work/transcript.txt"
curl -fsS --max-time 10 "$base$job/transcript.srt" | grep -q ' --> '

for format in mp3 m4a; do
    rate=8000
    if [ "$format" = m4a ]; then rate=48000; fi
    for seconds in 600 601; do
        file="boundary-$seconds.$format"
        set -- ffmpeg -nostdin -loglevel error -f lavfi -i "anullsrc=r=$rate:cl=mono" -t "$seconds" -y
        if [ -n "${TINYASR_TEST_CONTAINER:-}" ]; then
            docker exec "$TINYASR_TEST_CONTAINER" "$@" "/tmp/$file"
            docker cp "$TINYASR_TEST_CONTAINER:/tmp/$file" "$work/$file"
        else
            "$@" "$work/$file"
        fi
        if [ "$seconds" = 600 ]; then
            submit "$work/$file" 200
            test ! -s "$work/transcript.txt"
        else
            submit "$work/$file" 422
        fi
    done
done
