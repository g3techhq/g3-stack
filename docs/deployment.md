# Deployment

The template ships a container build for the fullstack web server. Android and
iOS are `dx bundle`, then the usual store process.

`compose.yml` is development only — it publishes a root-credentialed SurrealDB
on loopback and has no app service.

---

## Environment

The server reads these at startup. Debug builds also load `.env`; release builds
read only the real environment, so a container needs them supplied.

| Variable | Notes |
| --- | --- |
| `SURREALDB_HOST` | `ws://` or `wss://`. Use `wss://` for anything crossing a network you do not own. |
| `SURREALDB_USER` / `SURREALDB_PASSWORD` | Runtime credentials. Use a dedicated database user on a shared server. |
| `SURREALDB_AUTH_LEVEL` | `database` for a database-scoped runtime identity; `root` (the compatibility default) for existing local setups. Invalid values fail rather than silently broadening access. |
| `SURREALDB_NAMESPACE` / `SURREALDB_NAME` | Separate databases per environment — never point staging at production. |
| `SURREALDB_POOL_MIN` / `SURREALDB_POOL_MAX` | Database connections this app keeps open and may grow to under load (both default to 1). Every app on a database server has its own pool: keep the total across apps near 1 to 1.5 per database core. Optional: `SURREALDB_POOL_GROW_AT` (requests in flight on every connection before another opens, default 2) and `SURREALDB_POOL_IDLE_SECS` (default 300). |
| `PORT` / `IP` | What the server listens on. The image sets `8080` and `0.0.0.0`. |

The web image needs no URL of its own: the client calls the origin that served
it, so one image works behind any hostname. `SERVER_URL` only matters for mobile
builds — see [mobile.md](mobile.md).

If an app adds Google or Apple sign-in, its public client identifier is embedded
in the web bundle. Preserve one environment-neutral image by using one provider
identifier configured to allow every deployed origin or return URL. Supply that
same identifier as a Docker build argument for WASM and as a runtime variable
for server-side token validation. See [authentication.md](authentication.md#oauth-configuration-is-build-time-and-runtime).

---

## Building

```bash
rev=$(grep -m1 -oE 'Gateway3B/dioxus\?branch=main#[0-9a-f]{40}' Cargo.lock | cut -d'#' -f2)
docker build --build-arg DIOXUS_REV="$rev" -t my-app:latest .
```

`DIOXUS_REV` is the Dioxus fork commit `Cargo.lock` pins. The Dockerfile copies
`dx` from `ghcr.io/gateway3b/dioxus-cli:<commit>`, which the fork's "g3 CLI
image" workflow publishes for each commit, instead of compiling it, so the CLI
always matches the libraries.

The Dockerfile uses `cargo-chef`, so a dependency layer is cached and an
app-code change rebuilds only the app. The first build is slow — it compiles the
whole tree twice, once for the host server and once for WASM. The cook steps
build exactly what `dx bundle` then builds (the `wasm-release` and
`server-release` profiles, each target, each feature set); change one and the
other must follow, or every image recompiles everything.

The image builds `dx` from the g3 fork of Dioxus, the commit the libraries
come from. Docker caches that layer by its text, so after the fork moves,
rebuild without the cache (`--no-cache`) or `dx` and the libraries drift
apart. Release builds pre-compress the web assets with brotli (`[web]
pre_compress` in `Dioxus.toml`), and the server sends those copies itself.

The image exposes 8080 and reads `PORT` and `IP`.

### Health

| Path | Checks |
| --- | --- |
| `/api/v1/health` | Liveness — the process can serve HTTP |
| `/api/v1/health/ready` | Readiness — adds a SurrealDB round trip |

They are separate so a container runtime can tell "the process is wedged" from
"a dependency is down" and restart only in the first case. Point restart
policies at liveness and load-balancer registration at readiness.

The Dockerfile's `HEALTHCHECK` uses readiness, and a test in `src/health.rs`
asserts that it does.

---

## Running

A minimal production compose file. Two things in it are not optional:

```yaml
services:
  db-init:
    image: busybox:1.37
    user: "0:0"
    command: ["chown", "-R", "65532:65532", "/data"]
    volumes:
      - ./data-prod:/data
    restart: "no"

  db:
    image: surrealdb/surrealdb:v4.0.1
    restart: always
    command:
      - start
      - "--user=${DB_USER:?set DB_USER}"
      - "--pass=${DB_PASSWORD:?set DB_PASSWORD}"
      - surrealkv:///data/surrealkv
    volumes:
      - ./data-prod:/data
    depends_on:
      db-init:
        condition: service_completed_successfully
    ports:
      # Loopback. Docker's published ports bypass ufw and iptables, so an
      # unqualified "8000:8000" puts a root-credentialed database on every
      # interface of the host regardless of what the firewall says.
      - "127.0.0.1:${DB_PORT:-8000}:8000"
    healthcheck:
      test: ["CMD", "/surreal", "isready", "--endpoint", "http://127.0.0.1:8000"]
      interval: 10s
      timeout: 5s
      retries: 5

  app:
    # Digest-pinned and failing loudly. A mutable tag means a restart six months
    # from now silently deploys whatever moved under it.
    image: ${APP_IMAGE:?set APP_IMAGE to a digest-pinned image}
    restart: always
    depends_on:
      db:
        condition: service_healthy
    environment:
      SURREALDB_HOST: ws://db:8000
      SURREALDB_USER: ${DB_USER:?set DB_USER}
      SURREALDB_PASSWORD: ${DB_PASSWORD:?set DB_PASSWORD}
      SURREALDB_NAMESPACE: my-app
      SURREALDB_NAME: production
    ports:
      - "127.0.0.1:8080:8080"
```

Put TLS in front of it — a reverse proxy terminating HTTPS and forwarding to
8080. The session cookie is only as private as the transport.

---

## Schema changes

Release builds do not sync the schema. That is deliberate: SurrealKit's diff can
generate a destructive change, and a deploy is the wrong moment to discover
which one.

For a new, empty database, applying the schema directly is fine:

```bash
SURREALDB_HOST=... SURREALDB_USER=... SURREALDB_PASSWORD=... \
SURREALDB_NAMESPACE=... SURREALDB_NAME=... \
  surrealkit sync --fail-fast
```

For a database with data in it, use rollouts:

```bash
surrealkit rollout baseline                    # record the current state, once
surrealkit rollout plan --name add-tags        # generate a plan from the diff
# read database/rollouts/add-tags — this is the review step, not a formality
surrealkit rollout start add-tags
surrealkit rollout complete add-tags
```

Generated rollout files are committed, so what ran in production is in version
control alongside the code that expects it.

**Deploy order.** Apply an additive schema change (a new nullable field, a new
table, a new index) *before* the code that uses it, and a destructive one (a
dropped field, a narrowed type) *after* the last code that referenced it. A
deploy where the two cross produces errors on live traffic.

---

## Backups

`surreal export` writes a SurrealQL dump of a namespace and database, and
`surreal import` restores one. Whatever you wrap them in, the parts that matter:

- **Run it on a schedule and off the app host.** A backup on the same disk as
  the database is not a backup.
- **Restore it somewhere, on a schedule.** An untested backup is an assumption.
- **Keep the schema with the data.** A dump restored against a mismatched schema
  fails in ways that are hard to unpick; `database/schema/` at the matching
  commit is the other half of a restore.

---

## Mobile

```bash
SERVER_URL=https://app.example.com dx bundle --platform android --release
SERVER_URL=https://app.example.com dx bundle --platform ios --release
```

A release mobile build refuses to start without an HTTPS `SERVER_URL`. Signing,
deep links, and store requirements are in [mobile.md](mobile.md).

The manual **Build Mobile Artifacts** workflow keeps these expensive native
builds out of pull requests and normal `main` pushes. It uploads the Android
APK/AAB and the iOS IPA for 14 days, numbered with the run number so each
upload outnumbers the last. They are signed for the stores only when the
signing secrets in [mobile.md](mobile.md#releasing) are set; otherwise treat
them as compile outputs.

## In-app updates

Dev builds update themselves. A debug-signed APK installed by hand (the
`sideload` feature, which `just dev-android` and `just publish-dev` turn on)
checks `apps/<crate name>/latest.json` in the public
[g3techhq/releases](https://github.com/g3techhq/releases) repository at
launch, and offers to download, verify and install a newer one. Settings
shows the same in an **App updates** card. `src/updater.rs` holds the
configuration, `src/components/updates.rs` the prompt and the card; web,
server and store builds compile neither, and Play builds must never enable
`sideload` (its `updater-install` declares `REQUEST_INSTALL_PACKAGES`).

To finish the setup in a new app, once:

1. In a checkout of g3techhq/releases, generate the app's release key, with
   the crate name from `Cargo.toml`:

   ```bash
   node scripts/release-signing.mjs keygen ~/.g3-release <crate name>
   ```

2. Paste both lines of `~/.g3-release/<crate name>-updater.pub` into
   `UPDATER_PUBLIC_KEY` in `src/updater.rs`, replacing the placeholder, and
   commit it. Until then the updater logs that it is off and shows nothing.
   The `.key` file is the secret: keep it out of every repository.

Then, for each dev release, with `../releases` checked out on `main`:

```bash
SERVER_URL=https://staging.example.com just publish-dev --version 0.1.1 --notes @notes.md
```

It sets the version in `Cargo.toml` (Android's `versionCode` follows it and
must rise every time), builds the APK with `--features mobile,sideload`, and
runs the releases repository's `scripts/publish-local.mjs`, which signs it,
creates a pre-release and moves `latest.json`. `--dry-run` signs and prints
without publishing. Commit the version bump afterwards. The first install of
a sideloaded build is by hand (`adb install -r dist/<crate name>-<version>.apk`);
every later one comes through the app.

A desktop build, if the app adds a `desktop` feature, should enable
`g3-native-plugins/updater` in it and gate `updater::configure` and the
components on it as well: a desktop build always installs its own updates.
