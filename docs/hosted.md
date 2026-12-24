# Hosted mode

Hosted is how the g3 apps run on phones and desktops: the app's **web build**
runs inside the platform's WebView, and a small native **host** in the app
serves it and does what a page cannot. The design is `G3-WASM-WEBVIEW.md` in
the [Dioxus fork](https://github.com/Gateway3B/dioxus). It replaces the
"Rust drives the page across the WebView bridge" model of a plain `mobile` or
`desktop` build, so every interaction runs in the page, as on the web.

## Building

```bash
# A device or emulator, with the page hot-reloading from dx's devserver:
dx serve --android --hosted
dx serve --ios --hosted
dx serve --windows --hosted
# An installable build, with the page bundled. Name the phone's processor, or dx
# builds for this machine's:
dx build --android --hosted --release --target aarch64-linux-android
dx bundle --windows --hosted --release
```

`--hosted` builds the app twice: the web build with the `hosted-page`
feature, bundled into the app as `www/`, and the native app with
`hosted-host`, to which dx adds `mobile` or `desktop` for the platform. Under
`dx serve` the page comes from the devserver instead (RSX hot reload on the
device; a Rust change rebuilds the page and reloads it). Code that only the
host runs is built once: restart `dx serve` after changing it.

## Releases and page updates

Every release of a g3 app is hosted (`--hosted --release`). Each release also
publishes the page on its own, so installed apps can update the page over the
air:

- The release puts each platform's page under `pages` in the update feed.
  The host fetches, verifies and installs a newer page itself, without
  asking, and serves it from its next launch (the fork's
  `dioxus::hosted::pages`). g3-brand's `page-updates`, which each app's
  `hosted-host` turns on, points it at the app's feeds: a direct build reads
  the feed its in-app updater reads (`configure_updater`), a store build its
  channel's feed and only the page published for its store
  (`configure_page_updates`; `--page android-google_play=…`).
- A page reaches only hosts that speak its protocol (`abi`) and are at least
  as new as the release it was built against (`host_min`). A page that never
  finishes its first render is dropped after two launches, and the bundled
  page comes back.
- `publish-dev.mjs --page-only` (g3-platform) or Tawny's `just publish-page`
  publish pages alone. Use them only for a change to the page: no new
  `#[host]` function, host route, plugin or native dependency.

How it is built: the fork's `G3-WASM-WEBVIEW.md` ("Updates").

## What is automatic

An app adds the two features (see `Cargo.toml`) and nothing else:

- **Launch.** `dioxus::launch(App)` (or `LaunchBuilder`) starts the host in a
  host build. A desktop `Config` passed with `with_cfg` sets its window.
- **The page's origin.** `http://127.0.0.1:<port>`, the port fixed from the
  bundle identifier dx builds in, so the page's storage stays put between
  launches.
- **The backend.** Every request the page makes that is not a page file goes
  to the app's server URL (`server_url::configure`, which calls
  `dioxus::fullstack::set_server_url`), through the native cookie jar, so the
  session is the one the native build keeps.
- **Plugins.** g3-native-plugins' `hosted-page` and `hosted-host` carry Back,
  the media session, dark mode, deep links, clipboard and share, external
  links, and the updater from the page to the host. g3-route-transitions'
  `hosted` turns Back on in the page.

## What an app writes: `#[host]` functions

Anything else a page cannot do (a file dialog, a licence check against the
machine, the phone's own APIs) is a `#[host]` function:

```rust
use dioxus::prelude::*;

#[host]
pub async fn pick_folder() -> Result<Option<String>, HostError> {
    let folder = rfd::AsyncFileDialog::new().pick_folder().await;
    Ok(folder.map(|folder| folder.path().display().to_string()))
}
```

Call it from any component, in every build. In a hosted page it calls the
host; in the host, and in a native build that is not hosted, it runs the body;
in a plain browser it returns `HostError::unavailable()`. The body is never
compiled for wasm, so it can use native-only crates. Arguments and the `Ok`
value cross as JSON (owned, `Serialize`, `Deserialize`), and the body's
future must be `Send`; move blocking work into `spawn_blocking`.

## Porting an app

1. Add `hosted-page` and `hosted-host` as in this `Cargo.toml`.
2. Look for `#[cfg(target_os = "android")]`, `target_os = "ios"`,
   `feature = "mobile"` and `feature = "desktop"` in **UI code**. The page is a
   wasm build, so those branches no longer run on the phone. Each is one of:
   - a plugin call: nothing to do, the plugin forwards;
   - native work: move it into a `#[host]` function and call that;
   - a layout or wording choice: decide it from the page itself (g3-ui's
     platform, `dioxus::hosted::is_hosted()`), not from the target.
3. Native-only dependencies the page used directly move behind `#[host]`.
4. Build both ways (`dx build --android --hosted`, and `--windows` if the app
   ships there), and try the app's own native features on a device.

The page keeps browser storage (`localStorage`, IndexedDB) under its own
origin. The host's encrypted key-value store
(`g3_native_plugins::KeyValueStore`) is reached from a `#[host]` function.

## What the ports have taught

- **`sideload` must not turn on `mobile`.** dx gives the page the same
  `--features` as the host, so a feature that pulls in `mobile` puts native
  code into the wasm build. Release scripts already pass `mobile,sideload`.
- **Choosing by platform:** `dioxus::hosted::platform()` is the OS the app runs
  on, native or hosted. It answers "linux" or "windows" on a server, so for
  anything the server renders, narrow it to android/ios first.
- **Plugins in a `#[host]` function:** make the handle there with `new()`,
  as a component does (on one thread if it is not `Send`).
- **Downloads:** a WebView ignores blob download links; share the file instead.
- **Data moves:** what a native build kept natively but the page now keeps in
  browser storage (progress, caches) starts empty the first time an install
  runs hosted. Carry it over with a one-time `#[host]` read of the old keys
  where losing it matters.
- **Not bridged yet:** in-app purchases (call the plugin from `#[host]`
  functions).
- **Location:** use the `Geolocation` plugin. In a page hosted on iOS or macOS
  it asks the app; `navigator.geolocation` there asks a second time, in the name
  of "127.0.0.1". Elsewhere the WebView's own API works for a page.
- **WebSockets** (fullstack websocket server functions) pass through the host
  to the backend with the session cookie.
- **Desktop-first apps:** dx builds the page with `--no-default-features`, so
  `default = ["desktop"]` can stay; have `hosted-page` turn on a
  `web = ["dioxus/web"]` feature so the page has a renderer.
- **Startup values:** what the first render needs synchronously (a data
  folder, a mode) goes in `HostConfig::with_startup_fn(key, ..)`, which the
  page reads with `dioxus::hosted::startup_value::<T>(key)`; a native build reads it
  directly.
- **Blocking work in `#[host]` bodies:** a native build runs them on the UI
  thread, so file IO, encoding or long jobs go to a thread
  (`tokio::task::spawn_blocking`); long jobs run in the host and the page polls
  their progress.
- **Big data stays in the host:** pass ids and paths, and serve media from a
  host route (`HostConfig::default().with_routes(..)`) at the same URL the
  native build's asset handler uses.
- **Safe area** is not bridged yet: a hosted page's `SafeArea::start` and
  `set_bars_hidden` do nothing, so call them from `#[host]` functions.
- **Time in the page:** `std::time::{Instant, SystemTime}` panic in wasm; use
  `web-time`. `tokio::time::sleep` does not run there; use
  `dioxus::timers::sleep`.
- **Ordering:** a page that queues writes to the host must let them land
  before a host call that reads them.
