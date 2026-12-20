# `dx` comes from the CLI image for the Dioxus fork commit Cargo.lock pins,
# built once by the fork's "g3 CLI image" workflow; the image build passes that
# commit as DIOXUS_REV. A CLI from another commit fails to hydrate.
ARG DIOXUS_REV
FROM ghcr.io/gateway3b/dioxus-cli:${DIOXUS_REV} AS dioxus-cli

# Multi-stage build for the fullstack web server. The builder keeps target/ in a
# BuildKit cache mount, so a change recompiles only what it touches.
FROM rust:1.95.0-trixie AS toolchain
# The web client is a wasm build.
RUN rustup target add wasm32-unknown-unknown

# `ring` (via rustls) needs a C toolchain to build.
RUN apt-get update \
    && apt-get install -y --no-install-recommends clang llvm curl ca-certificates \
    && rm -rf /var/lib/apt/lists/*

# The Dioxus CLI produces the bundle. Until Dioxus 0.8.0 it is the g3 fork's
# build for the exact commit Cargo.lock pins (see the top of this file), so a
# cached layer can never hold a CLI from another commit.
COPY --from=dioxus-cli /dx /.cargo/bin/dx
ENV PATH="/.cargo/bin:$PATH"

# `getrandom` needs to be told it is running in a browser on the wasm target.
RUN printf '[target.wasm32-unknown-unknown]\nrustflags = ["--cfg", "getrandom_backend=\\"wasm_js\\""]\n' \
      > /usr/local/cargo/config.toml

WORKDIR /app
# The toolchain rust-toolchain.toml pins, with its wasm target, installed
# here once instead of by the first cargo command of every build.
COPY rust-toolchain.toml ./
RUN rustup toolchain install

FROM toolchain AS builder
COPY . .

# No SERVER_URL here. The web client calls the origin that served it, so one
# image works behind any hostname. Only mobile builds compile a URL in — see
# src/server_url.rs.
#
# `--debug-symbols false`: dx 0.7.9 had wasm-opt parse DWARF it could not
# handle, swallowed the crash, and shipped the unoptimized wasm (Dioxus #5705).
# The fork defaults release builds to no debug symbols (#5912) and fails on a
# wasm-opt error (#6027); drop the flag once a release build is seen running
# wasm-opt.
# The legal links Settings shows are compiled into the client (src/components/settings.rs):
# `docker build --build-arg PRIVACY_POLICY_URL=https://.. --build-arg TERMS_URL=https://..`.
ARG PRIVACY_POLICY_URL=
ARG TERMS_URL=
# target/ and Cargo's download caches are BuildKit cache mounts kept on the
# building machine, never in the image. A release that bumps one dependency
# recompiles that crate and the app, not every crate: cargo-chef's cooked
# layer was rebuilt whole on any lockfile change (15 of a 25-minute build).
# The patched crates live under target/, so they are made inside the mount,
# and the bundle is copied out of it for the runtime stage.
RUN --mount=type=cache,id=g3-app-target,target=/app/target,sharing=locked \
    --mount=type=cache,id=g3-app-cargo-registry,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,id=g3-app-cargo-git,target=/usr/local/cargo/git,sharing=locked \
    sh scripts/patch-crates.sh && \
    dx bundle --platform web -r --locked --debug-symbols false && \
    rm -rf /app/web-dist && cp -r target/dx/g3-app/release/web /app/web-dist

FROM debian:trixie-slim AS runtime
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/*

COPY --from=builder /app/web-dist/ /usr/local/app

ENV PORT=8080
ENV IP=0.0.0.0
EXPOSE 8080

# Readiness, not liveness: this one fails while the database is unreachable.
HEALTHCHECK --interval=30s --timeout=5s --start-period=30s --retries=3 \
    CMD curl -fsS http://127.0.0.1:8080/api/v1/health/ready || exit 1

WORKDIR /usr/local/app
# dx always names the bundled server executable `server`.
RUN test -x /usr/local/app/server && test -s /usr/local/app/public/index.html
ENTRYPOINT ["/usr/local/app/server"]
