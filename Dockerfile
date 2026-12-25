# syntax=docker/dockerfile:1

FROM debian:trixie-slim AS pdfium
ARG TARGETARCH
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/*
COPY deploy/pdfium.sh /pdfium.sh
RUN sh /pdfium.sh "$TARGETARCH" /pdfium

FROM debian:trixie-slim AS models
ARG TARGETARCH
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl unzip \
    && rm -rf /var/lib/apt/lists/*
COPY deploy/onnxruntime.sh deploy/tashkeel-models.sh deploy/waraqa-models.sh deploy/tinyasr-models.sh deploy/tinyasr.sha256 /deploy/
COPY deploy/licenses/ /deploy/licenses/
RUN sh /deploy/onnxruntime.sh "$TARGETARCH" /onnxruntime \
    && sh /deploy/tashkeel-models.sh /models \
    && sh /deploy/waraqa-models.sh /models \
    && sh /deploy/tinyasr-models.sh /models

FROM rust:1.100.1-trixie AS builder
ENV CARGO_TARGET_DIR=/build/target
WORKDIR /build
COPY mise.toml deploy/install-topcoat.sh ./

RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    --mount=type=cache,target=/build/target \
    sh install-topcoat.sh

COPY Cargo.toml Cargo.lock rust-toolchain.toml ./
COPY deploy/tinyasr.sha256 deploy/
COPY src/ src/
# Only for Cargo to resolve the lockfile; the image does not build it.
COPY crates/ crates/
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    --mount=type=cache,target=/build/target \
    cargo build --locked --release --bin arlang-tools \
    && topcoat asset bundle --release --bin arlang-tools \
    && mkdir -p /out \
    && cp target/release/arlang-tools /out/ \
    && cp -a target/release/assets /out/assets

FROM debian:trixie-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl ffmpeg \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --create-home arlang
WORKDIR /app
COPY --from=builder /out/ ./
COPY src/app/vendor/pdfjs/LICENSE /usr/share/doc/pdfjs/LICENSE
COPY src/app/vendor/pdfjs/wasm/LICENSE_* /usr/share/doc/pdfjs/wasm/
COPY --from=pdfium /pdfium/lib/libpdfium.so ./libpdfium.so
COPY --from=pdfium /pdfium/LICENSE /usr/share/doc/pdfium/LICENSE
COPY --from=pdfium /pdfium/licenses/ /usr/share/doc/pdfium/licenses/
COPY --from=models /onnxruntime/libonnxruntime.so ./libonnxruntime.so
COPY --from=models /onnxruntime/LICENSE /usr/share/doc/onnxruntime/LICENSE
COPY --from=models /onnxruntime/ThirdPartyNotices.txt /usr/share/doc/onnxruntime/ThirdPartyNotices.txt
COPY --from=models /models/shakkelha/ ./models/shakkelha/
COPY --from=models /models/catt/ ./models/catt/
COPY --from=models /models/licenses/ /usr/share/doc/tashkeel/
COPY --from=models /models/tinyasr/ ./models/tinyasr/
COPY deploy/licenses/tinyasr/ /usr/share/doc/tinyasr/
COPY --from=models /models/waraqa/ ./models/waraqa/
COPY --from=models /models/waraqa-licenses/ /usr/share/doc/waraqa/
USER arlang
ENV HOST=0.0.0.0 PORT=3000 TMPDIR=/tmp
ENV MALLOC_MMAP_THRESHOLD_=131072 MALLOC_ARENA_MAX=2
ENV TINYASR_MODEL_CACHE=/app/models TASHKEEL_MODEL_CACHE=/app/models WARAQA_MODEL_CACHE=/app/models ORT_DYLIB_PATH=/app/libonnxruntime.so
EXPOSE 3000
HEALTHCHECK --interval=30s --timeout=5s --start-period=60s --retries=3 \
    CMD curl --fail --silent --show-error --max-time 4 "http://127.0.0.1:${PORT}/health" || exit 1
STOPSIGNAL SIGTERM
ENTRYPOINT ["/app/arlang-tools"]
