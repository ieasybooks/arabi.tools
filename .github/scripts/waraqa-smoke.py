#!/usr/bin/env python3
"""Check the packaged Waraqa v1 OCR model through the running image's public HTTP interface."""

import argparse
import http.cookiejar
import json
import struct
import time
import urllib.error
import urllib.request
import zlib


def blank_png(width: int = 128, height: int = 128) -> bytes:
    """Build a valid white RGB PNG using only the Python standard library."""
    raw = b"".join(b"\x00" + b"\xff" * (width * 3) for _ in range(height))

    def chunk(tag: bytes, data: bytes) -> bytes:
        crc = zlib.crc32(tag + data) & 0xFFFFFFFF
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", crc)

    ihdr = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b"")


def multipart(fields: dict[str, str], file_name: str, file_bytes: bytes, content_type: str) -> tuple[bytes, str]:
    boundary = "----waraqa-smoke-boundary"
    parts = []
    for key, value in fields.items():
        parts.append(
            f'--{boundary}\r\nContent-Disposition: form-data; name="{key}"\r\n\r\n{value}\r\n'.encode()
        )
    parts.append(
        (
            f'--{boundary}\r\nContent-Disposition: form-data; name="file"; filename="{file_name}"\r\n'
            f"Content-Type: {content_type}\r\n\r\n"
        ).encode()
        + file_bytes
        + b"\r\n"
    )
    parts.append(f"--{boundary}--\r\n".encode())
    return b"".join(parts), f"multipart/form-data; boundary={boundary}"


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--url", default="http://127.0.0.1:3000")
    args = parser.parse_args()
    base = args.url.rstrip("/")
    opener = urllib.request.build_opener(
        urllib.request.ProxyHandler({}),
        urllib.request.HTTPCookieProcessor(http.cookiejar.CookieJar()),
    )

    def get(path: str) -> bytes:
        with opener.open(base + path, timeout=15) as response:
            return response.read(512 * 1024)

    deadline = time.monotonic() + 120
    while 'id="upload-form"' not in get("/ocr").decode("utf-8"):
        if time.monotonic() >= deadline:
            raise RuntimeError("The image's Waraqa OCR model did not initialize")
        time.sleep(0.5)

    req = urllib.request.Request(base + "/ocr/jobs", data=b"", method="POST")
    with opener.open(req, timeout=15) as response:
        reservation = json.loads(response.read().decode("utf-8"))

    body, content_type = multipart({"model": "waraqa"}, "blank.png", blank_png(), "image/png")
    upload_req = urllib.request.Request(
        base + reservation["upload"],
        data=body,
        headers={"Content-Type": content_type},
        method="POST",
    )
    with opener.open(upload_req, timeout=30) as response:
        job = json.loads(response.read().decode("utf-8"))

    deadline = time.monotonic() + 60
    while True:
        try:
            pages = json.loads(get(job["next"] + "/document.json").decode("utf-8"))
            break
        except urllib.error.HTTPError as error:
            if error.code != 404:
                raise
            error.close()
            if time.monotonic() >= deadline:
                raise RuntimeError("The image's Waraqa OCR job did not finish") from error
            time.sleep(0.2)

    if not isinstance(pages, list) or len(pages) != 1 or pages[0].get("page") != 1:
        raise RuntimeError(f"Unexpected Waraqa JSON output: {pages!r}")
    docx = get(job["next"] + "/document.docx")
    if not docx.startswith(b"PK"):
        raise RuntimeError("Waraqa DOCX download was not a valid archive")
    _ = get(job["next"] + "/document.txt")
    print("waraqa: real CPU OCR inference and TXT/DOCX/JSON downloads passed")


if __name__ == "__main__":
    main()
