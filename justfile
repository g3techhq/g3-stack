set windows-shell := ["powershell.exe", "-NoLogo", "-NoProfile", "-Command"]

default:
    @just --list

# Template repository only: rewrite the `.liquid` twins `dx new` renders,
# after changing a file that carries the app's name. CI checks they are current.
template:
    node scripts/template.mjs

# One-time setup after cloning.
setup:
    npm install
    lefthook install

# --- Run ------------------------------------------------------------------

# The patched dependency crates Cargo.toml points at (patches/, see
# scripts/patch-crates.sh). Every recipe that runs cargo or dx depends on it;
# it does nothing when they are current. Run it once before a bare `dx serve`.
patch-crates:
    sh scripts/patch-crates.sh

# Web dev server on http://localhost:8080 (also runs the server build).
dev: patch-crates
    dx serve

# Android emulator/device, as a sideloaded dev build: it has the in-app
# updater (`sideload`). Never the build for Google Play; see docs/mobile.md.
dev-android: patch-crates
    dx serve --platform android --features sideload

# iOS simulator (macOS only).
dev-ios: patch-crates
    dx serve --platform ios

# Start SurrealDB in the background.
db-up:
    docker compose up -d db

db-down:
    docker compose down

# Stop SurrealDB and delete its data; the next `just dev` reapplies the schema.
[confirm("Delete all local database data?")]
db-reset:
    docker compose down
    node -e "require('fs').rmSync('data', { recursive: true, force: true })"

# Apply database/schema by hand (`dx serve` also does this in debug builds).
db-sync:
    surrealkit sync --fail-fast

# Load the demo data. Safe to re-run: every statement is an UPSERT.
db-seed:
    surrealkit seed

# --- Release --------------------------------------------------------------

# Build a debug-signed APK with the updater and publish it to g3techhq/releases
# (needs `../releases` and the app's key in ~/.g3-release). For example
# `just publish-dev --version 0.1.1 --notes @notes.md`; docs/deployment.md.
publish-dev *args:
    node scripts/publish-dev.mjs {{args}}

# --- Quality --------------------------------------------------------------

format: patch-crates
    cargo fmt --all
    npm run format:web

format-check: patch-crates
    cargo fmt --all -- --check
    npm run format:web:check

check: check-web check-server check-mobile check-sideload

check-web: patch-crates
    cargo check

check-server: patch-crates
    cargo check --no-default-features --features server

check-mobile: patch-crates
    cargo check --no-default-features --features mobile

# The sideloaded Android build, with the in-app updater.
check-sideload: patch-crates
    cargo check --no-default-features --features mobile,sideload

lint: patch-crates
    cargo clippy --all-targets --no-deps
    cargo clippy --all-targets --no-default-features --features server --no-deps
    cargo clippy --no-default-features --features mobile --no-deps
    cargo clippy --no-default-features --features mobile,sideload --no-deps
    npm run lint:web

lint-strict: patch-crates
    cargo clippy --all-targets --no-deps -- -D warnings
    cargo clippy --all-targets --no-default-features --features server --no-deps -- -D warnings
    cargo clippy --no-default-features --features mobile --no-deps -- -D warnings
    cargo clippy --no-default-features --features mobile,sideload --no-deps -- -D warnings

# The iOS target, which nothing above compiles (macOS with Xcode only; CI runs
# it on macos-26).
lint-ios: patch-crates
    cargo clippy --target aarch64-apple-ios --no-default-features --features mobile --no-deps -- -D warnings

test-rust: patch-crates
    cargo test
    cargo test --no-default-features --features server

test-scripts:
    npm run test:scripts

test: test-rust test-scripts

# End-to-end browser tests (starts its own `dx serve` unless PLAYWRIGHT_BASE_URL is set).
test-ui:
    npm run test:ui

spell:
    typos

security: patch-crates
    cargo deny check

# What the pre-push hook runs: fast, local-only.
pre-push: format-check check-web test-rust spell

# Everything CI runs.
quality: format-check check lint test spell

ci: quality security

# Readability rules inside RSX, checked without rewriting source.
style-check:
    node scripts/rust-style.mjs

style-report:
    node scripts/rust-style.mjs --report

style-test:
    node --test scripts/rust-style.test.mjs
