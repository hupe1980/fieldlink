# fieldlinkd with its screens, as one image. Build: `docker build -t fieldlink .`
# Base images are pinned by digest; bump them together with rust-toolchain.toml.

# ── the WebAssembly module the screens run ─────────────────────────────────────
FROM rust:1.94-bookworm@sha256:6ae102bdbf528294bc79ad6e1fae682f6f7c2a6e6621506ba959f9685b308a55 AS wasm
WORKDIR /src
RUN rustup target add wasm32-unknown-unknown
COPY Cargo.toml Cargo.lock rust-toolchain.toml ./
COPY crates ./crates
COPY services ./services
COPY tools ./tools
COPY xtask ./xtask
COPY catalog ./catalog
COPY schemas ./schemas
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,target=/src/target \
    cargo build --locked -p fieldlink-wasm --profile wasm --target wasm32-unknown-unknown \
 && cp target/wasm32-unknown-unknown/wasm/fieldlink_wasm.wasm /fieldlink.wasm

# ── the screens ─────────────────────────────────────────────────────────────────
FROM node:24-bookworm-slim@sha256:873f586f3794f52281bd039bf02c048a0be08fde619338f9941bad1eb6b34530 AS web
WORKDIR /src/web
COPY web/package.json web/package-lock.json ./
RUN npm ci --no-audit --no-fund
COPY web ./
COPY --from=wasm /fieldlink.wasm ./public/fieldlink.wasm
RUN npm run build

# ── the service, with the screens embedded ──────────────────────────────────────
FROM rust:1.94-bookworm@sha256:6ae102bdbf528294bc79ad6e1fae682f6f7c2a6e6621506ba959f9685b308a55 AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock rust-toolchain.toml ./
COPY crates ./crates
COPY services ./services
COPY tools ./tools
COPY xtask ./xtask
COPY catalog ./catalog
COPY schemas ./schemas
COPY --from=web /src/web/dist ./web/dist
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,target=/src/target \
    cargo build --locked --release -p fieldlinkd -p fieldlink \
 && install -D target/release/fieldlinkd target/release/fieldlink -t /out/bin \
 && mkdir -p /out/var/lib/fieldlink/blobs

# ── run ─────────────────────────────────────────────────────────────────────────
FROM gcr.io/distroless/cc-debian12:nonroot@sha256:9dac0a79194e45a7da0158a9c6da57b217585af0786db3845d1f0ec1a0dd182f AS runtime
COPY --from=build /out/bin/ /usr/local/bin/
# The sample catalogues and data directory, for a first start and development mode;
# a deployment mounts its own and points FIELDLINK_DATA_DIR and FIELDLINK_CATALOG_DIR there.
COPY catalog /usr/share/fieldlink/catalog
COPY examples /usr/share/fieldlink/examples
COPY --from=build --chown=65532:65532 /out/var/lib/fieldlink /var/lib/fieldlink
VOLUME ["/var/lib/fieldlink"]
ENV FIELDLINK_LISTEN=0.0.0.0:8080 \
    FIELDLINK_BLOB_DIR=/var/lib/fieldlink/blobs \
    FIELDLINK_DATA_DIR=/usr/share/fieldlink/examples/musterstadt \
    FIELDLINK_CATALOG_DIR=/usr/share/fieldlink/catalog/example-msb
EXPOSE 8080
# Probes and metrics listen on 127.0.0.1:8081 inside the container; to scrape them
# from outside, set FIELDLINK_OPS_LISTEN=0.0.0.0:8081 and publish that port privately.
# The image has no shell and no HTTP client: the binary probes itself.
HEALTHCHECK --interval=10s --timeout=5s --start-period=10s --retries=3 \
    CMD ["/usr/local/bin/fieldlinkd", "healthcheck"]
USER nonroot:nonroot
ENTRYPOINT ["/usr/local/bin/fieldlinkd"]
