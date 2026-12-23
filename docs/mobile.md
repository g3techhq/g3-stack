# Android and iOS

The same `src/` runs on phones, in a native WebView, with the `mobile` feature.
The server is the same server: a phone calls your server functions over HTTPS.

---

## Setup

Follow the Dioxus guide for the platform toolchains:
[dioxuslabs.com/learn/0.7/guides/platforms/mobile](https://dioxuslabs.com/learn/0.7/guides/platforms/mobile).

- **Android:** Android Studio, an SDK and NDK, and `rustup target add
  aarch64-linux-android x86_64-linux-android`. Set `ANDROID_HOME` and
  `ANDROID_NDK_HOME`.
- **iOS:** macOS, Xcode, and `rustup target add aarch64-apple-ios
  aarch64-apple-ios-sim`.

## Running

Start the database, then:

```bash
just dev-android   # an emulator or a connected device
just dev-ios       # the iOS simulator
```

`dx serve --platform android|ios` runs the fullstack server on your machine and
points the app at it, so in development there is nothing to configure.

`just dev-android` builds with the `sideload` feature: a dev APK that checks
g3techhq/releases and installs its own updates once the app has a release key
(see [deployment.md](deployment.md#in-app-updates)). The store builds below
never enable it. `just publish-dev` publishes such a build.

---

## How a phone talks to the server

### SERVER_URL

A web page calls the server that served it. An installed app has no such
origin, so its server has to be compiled in. `src/server_url.rs` handles it:

| Build | Where calls go |
| --- | --- |
| Web, any | The page's own origin. `SERVER_URL` is ignored |
| Mobile, debug, `SERVER_URL` unset | The `dx serve` dev server, found automatically |
| Mobile, debug, `SERVER_URL` set | That URL. HTTP is allowed for `localhost` only |
| Mobile, release | `SERVER_URL`, which **must** be set and **must** be HTTPS, or the build panics at startup |

`SERVER_URL` is read at compile time:

```bash
SERVER_URL=https://app.example.com dx bundle --android --release --hosted --target aarch64-linux-android
```

Validation rejects anything but a bare origin — no path, query, or credentials —
because server functions live at `/api/..` on it, and a path would be prepended
to every call.

### Cookies

The session is a cookie. A browser keeps cookies; a native HTTP client does not.
g3-auth's `mobile` feature (enabled by this app's `mobile` feature) stores them in
the Keychain on iOS and the Keystore on Android, and `main` calls
`g3_auth::init()` before launch. Without it, sign-in succeeds and every following
call is a 401, and a relaunch signs everyone out.

On a simulator or emulator whose keychain is unavailable it falls back to an
encrypted file. That fallback is compiled out of release builds.

### Signed-out launches

On the web, a signed-out page load is redirected by the server to the splash. A
native app makes no page load: it starts its router at `/`. That is why the
splash *is* `/` — both paths arrive at the same screen that asks the server once
whether there is a session. See [authentication.md](authentication.md).

---

## Platform feel

- **Back.** Android's Back gesture and iOS's left-edge swipe run the same
  animated pop as the in-app back button, and do the platform's normal thing at
  the root. See [navigation.md](navigation.md).
- **Mode.** The template defaults to iOS styling everywhere and lets the user
  switch in Settings. To follow the device instead, call
  `g3_ui::init_auto_mode()`, leave g3-route-transitions' platform unset (its
  `platform()` falls back to `detect_platform()`), and drop the stored
  preference.
- **Safe areas and the keyboard.** g3-ui's shell pads for notches and the home
  indicator. Keep content inside `Body` and it is handled.
- **First paint.** The WebView paints its first page before the app's first
  render, and only a web build puts the stylesheets in that page's head. `main`
  launches with `app::native_head()`, a `g3_ui::NativeHead` with the
  stylesheets and the theme's colors, so the app never shows unstyled or on a
  white page. Add any new stylesheet there as well as to its `document::Link`.

---

## Deep links

Opening `https://app.example.com/notes/abc` on a phone with the app installed
can open the app on that note. Three pieces:

1. **Declare the domain.** The template ships the table commented out, so a
   new app declares no domain it does not own. Uncomment it in `Dioxus.toml`
   with your domain:

   ```toml
   [deep_links]
   hosts = ["app.example.com"]
   paths = ["/notes/*"]
   ```

2. **Prove you own it.** Serve `/.well-known/apple-app-site-association` and
   `/.well-known/assetlinks.json` from that domain. `g3-native-plugins` builds
   both files; with its `axum` feature each one is a router to merge into the
   server's. Turn that feature on for the server build only, so the web and
   mobile builds stay free of a web server:

   ```toml
   server = [
       # ...
       "g3-native-plugins/axum",
   ]
   ```

   Then, in the server's `main` in `src/main.rs`, merge them beside the health
   router, after the layers, so a platform's fetch needs no session (the auth
   guard lets `/.well-known/` through either way):

   ```rust
   use g3_native_plugins::deep_links::{AndroidAssetLinks, AppleAppSiteAssociation};

   let apple = AppleAppSiteAssociation::new("TEAMID", "com.example.g3app", ["/notes/*"]).to_file();
   let android = AndroidAssetLinks::new("com.example.g3app", ["AA:BB:.."]).to_file();

   let router = dioxus::server::router(App)
       // ...the layers...
       .merge(apple.router())
       .merge(android.router())
       .merge(crate::health::health_router(Arc::clone(&db)));
   ```

   A server that is not axum serves each file's `body` at its `path`, as its
   `content_type`.

3. **Receive the URL.** Enable the `deep-links` feature, call
   `DeepLinks::new().prepare()` in `main` before launch, and loop on
   `DeepLinks::new().next_link().await` somewhere that can navigate. The
   crate README covers the cold-start and Android launch-mode details.

---

## Releasing

```bash
SERVER_URL=https://app.example.com \
  dx bundle --android --release --hosted --no-default-features --fullstack false \
  --target aarch64-linux-android --package-types aab
SERVER_URL=https://app.example.com \
  dx bundle --ios --release --hosted --no-default-features --fullstack false \
  --package-types ipa
```

Released apps are hosted ([hosted.md](hosted.md)): `--hosted` builds the web app
first and packs it into the native one. Two things look optional and are not:

- **`--target aarch64-linux-android`.** Without it, dx builds for the machine it
  runs on. On a PC or a CI runner that is x86_64, which no phone runs.
- **An empty `target/dx`.** dx packs the page of every earlier build it finds
  there. Delete the folder before a build by hand.

The **Build Mobile Artifacts** workflow (`.github/workflows/build-mobile.yml`)
does the same on CI, with what a store upload needs on top. The store-release
fixes it relies on (`versionCode`, `--appstore`, icons, signed Swift
frameworks) are in the g3 fork's `dx`, not in 0.7.9.

- **Build numbers.** Every upload needs a higher one than the last. The
  workflow passes its run number as `DX_ANDROID_VERSION_CODE` (Android's
  `versionCode`) and `DX_BUNDLE_VERSION` (iOS's `CFBundleVersion`); locally,
  set them yourself or use `--version-code` / `--bundle-version`.
- **Android signing.** `dx` signs with a keystore named under
  `[bundle.android]` in `Dioxus.toml` (`jks_file`, `jks_password`,
  `key_alias`, `key_password`), as plain values, so never commit that table.
  Don't move it to `[android.signing]`, which dx's own docs name: dx accepts
  that table and ignores it, signs the APK with Android's debug key and leaves
  the AAB unsigned. dx looks for `jks_file` from the folder that holds
  `target/`. The password and the alias may not hold any of
  `" $ \ & < > = '` or a backtick, which dx would garble.
  The workflow adds the table on the runner when the `ANDROID_UPLOAD_KEYSTORE_BASE64`,
  `ANDROID_UPLOAD_KEYSTORE_PASSWORD`, `ANDROID_UPLOAD_KEY_ALIAS` and
  `ANDROID_UPLOAD_KEY_PASSWORD` secrets exist. Use Play App Signing with an
  upload key. The Gradle project `dx` generates holds the passwords too, so
  never upload or commit `target/`.
- **iOS signing.** With the `IOS_DISTRIBUTION_CERTIFICATE_BASE64` (a `.p12`),
  `IOS_DISTRIBUTION_CERTIFICATE_PASSWORD` and `IOS_APPSTORE_PROFILE_BASE64`
  secrets, the workflow installs an Apple Distribution certificate and an App
  Store provisioning profile on the runner and bundles with `--appstore`.
  Without them the IPA is unsigned.
- **Checks.** The Android job stops unless both bundles hold the page once, are
  for arm64 only and, when there is a key, are signed with it. Without a key,
  the artifact is named `UNSIGNED`. The hosted iOS build has not been tried yet:
  open the first IPA on a phone before it goes to Apple.

Before the first store submission:

- Set `[bundle] identifier` (lowercase reverse DNS; it can never change once
  published) and `publisher` in `Dioxus.toml`, and replace the icon: draw a
  full-bleed `assets/icon/icon.svg` with the mark inside the centre 62%, then
  `npm run icon -- assets/icon/icon.svg`. dx renders the Android launcher
  icons from the SVG (`[bundle] icon`); the script writes `icon-1024.png`,
  the opaque RGB icon `[ios] icon` names, and `icon-512.png` for the Play
  listing.
- `ios/PrivacyInfo.xcprivacy` declares the required-reason APIs that Rust's
  standard library and tokio use. Add any your own code or crates call.
- `[ios.plist] ITSAppUsesNonExemptEncryption = false` answers the export
  compliance question for an app that only uses HTTPS. Set it to `true` if you
  add encryption of your own.
- Check `[android] target_sdk` against Google Play's current target API rule,
  and the iOS job's Xcode against what App Store Connect requires. The workflow
  runs on `macos-26` and stops unless Xcode is 26 or newer; raise both when
  Apple raises the SDK rule.
- Both stores require **in-app account deletion** for any app with accounts.
  The template ships it: Settings → Delete account, backed by `delete_account`
  in `src/auth/account.rs`.
- Both stores require a privacy policy URL, and Apple requires Sign in with
  Apple if you offer any other third-party sign-in.
- **Privacy policy and terms in the app.** Apple also wants the privacy
  policy reachable from inside the app (guideline 5.1.1(i)). Settings shows a
  **Legal** card with a row for each of `PRIVACY_POLICY_URL` and `TERMS_URL`,
  opened in the system browser, when they are set at build time: in the
  shell or CI environment that runs `dx bundle` (the mobile workflow reads the
  repository variables of the same names), or in `.env`, which `build.rs`
  reads. The web image takes them as build arguments. Unset, the card is not
  shown, so set at least the privacy policy before a store build.
