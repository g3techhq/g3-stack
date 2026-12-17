# Native plugins

[`g3-native-plugins`](https://github.com/g3techhq/g3-native-plugins) is how a
Dioxus app reaches what a WebView cannot: the share sheet, the keychain, Sign in
with Apple, system Back. One call site serves web, Android, and iOS.

---

## Enabling a plugin

Each plugin is a Cargo feature. The template enables four:

```toml
g3-native-plugins = { version = "0.7", features = ["back-button", "clipboard", "external-url", "safe-area"] }
```

| Feature | Android | iOS | Web | What it does |
| --- | --- | --- | --- | --- |
| `back-button` | yes | yes | — | System Back and the iOS edge swipe. Wired to navigation already; see [navigation.md](navigation.md). A browser keeps its own Back |
| `clipboard` | yes | yes | yes | Copy, and the native share sheet (Web Share in a browser; where there is none, `share` copies and `has_share_sheet()` says so) |
| `external-url` | yes | yes | yes | Open a URL in the system browser (a new tab on the web) |
| `safe-area` | yes | — | — | Keeps the header and tab bar clear of Android's status and gesture bars, which older WebViews leave at 0 for `env(safe-area-inset-*)`. Started by `ThemedShell` in `src/app.rs`; also hides the bars (`set_bars_hidden`). iOS and browsers report `env()` correctly |
| `storage` | yes | yes | yes\* | Key-value storage in the Keystore / Keychain. \*`localStorage` on web, **unencrypted** |
| `auth` | yes | yes | — | Google Sign-In (Android), Sign in with Apple (iOS). In a browser, g3-auth's `GoogleSignIn` and `AppleSignIn` sign in through the server instead |
| `deep-links` | yes | yes | — | Receive the URL a universal link or App Link opened the app with. In a browser the router already has it |
| `appearance` | yes | yes | yes | The system's dark-mode setting, and `dark_changed()` to follow it |
| `geolocation` | yes | yes | yes | Position requests and the permission prompt (the Geolocation API in a browser, HTTPS only) |
| `camera-microphone` | yes | yes | yes | Permission state and prompts around `getUserMedia` |
| `media` | yes | yes | yes | Background playback, lock-screen controls (the Media Session API in a browser), picture-in-picture |
| `in-app-purchases` | yes | yes | — | StoreKit 2 and Play Billing: products, purchases, subscriptions, restore |
| `notifications` | yes | yes | yes | Local notifications, shown now or scheduled, with buttons, replies and Android channels. A browser's are text only, and a schedule there fires only while the page is open |
| `push-notifications` | yes | yes | yes | APNs, Firebase Cloud Messaging and Web Push: tokens, messages and taps. Needs a Firebase project on Android, a VAPID key on the web |
| `updater` | yes | yes | — | Updates the installed app from signed releases: an APK (with `updater-install`), desktop installers, iOS ad hoc builds. The template's `sideload` feature wires it up; see [deployment.md](deployment.md#in-app-updates) |

"—" means the calls compile and do nothing, answer `Err`, or report a neutral
state. **Every handle and call exists on every target**, the server build
included, which is what lets one dependency line and one call site serve every
target — and also means an unsupported platform shows up as nothing happening,
not as a build error. Check this table first, or ask the handle: each has
`is_supported()`, so a screen can hide a button the platform cannot back.

The crate README has the details for each, desktop included: required
`Dioxus.toml` permissions, provisioning, and the platform differences each one
surfaces.

---

## Calling one

Each plugin is a handle, made where it is used: `Clipboard::new()`,
`ExternalUrl::new()`, `Geolocation::new()`. There is no provider and no
context; every handle of a plugin reaches the same process-wide native object.
Handles are `Copy` with `&self` methods, and a call that waits for the platform
is an `async fn`, so move the handle into a task and await it there:

```rust
use g3_native_plugins::Clipboard;

#[component]
fn ShareButton() -> Element {
    let clipboard = Clipboard::new();

    rsx! {
        Button {
            onclick: move |_| {
                spawn(async move {
                    if let Err(error) = clipboard.share("Built on the g3 stack".to_string()).await {
                        dioxus::logger::tracing::warn!("{error}");
                    }
                });
            },
            "Share"
        }
    }
}
```

No `cfg` anywhere: the server build has the same handles, and since event
handlers never run there, it only renders. Keep it that way, and never wrap
the `rsx!` itself in `cfg`. The server renders HTML that the WASM client then
hydrates, and a tree that differs between the two breaks hydration in a way
that surfaces as unrelated event handlers silently doing nothing.

A component or function that needs a plugin makes the handle itself, or takes
the one handle it needs as a prop or parameter; never pass a bundle of
plugins around.

`NativePluginDemos` in `src/components/settings.rs` is a working example with
three plugins.

### Results arrive by awaiting

Plugins whose answer comes back later — sign-in, location, purchases — are
`async fn`s that return it: the native side notifies Rust when the answer is
stored, and the waiting task wakes. Nothing polls. (For Google and Apple
sign-in you do not write this: `g3_auth::google::GoogleSignIn` and
`g3_auth::apple::AppleSignIn` do it and post the credential to the server;
see [authentication.md](authentication.md).)

```rust
let challenge = prepare_apple_signin(true, None).await?;
let auth = g3_native_plugins::Auth::new();
// `Ok(None)` is a cancel.
if let Some(credential) = auth
    .sign_in_with_apple(&challenge.state, &challenge.nonce)
    .await?
{
    // Consume the stored challenge, compare state, verify the hashed
    // nonce in the ID token, and exchange authorization_code.
}
```

What arrives on its own — deep links, notification taps, pushes, purchases
completed elsewhere — is a stream, `async fn next_…()`, read from one loop:

```rust
use_future(move || async move {
    let deep_links = g3_native_plugins::DeepLinks::new();
    while let Ok(url) = deep_links.next_link().await {
        // Navigate.
    }
});
```

Where the plugin has nothing (deep links in a browser) a request fails at once
and a stream never yields, so the loop waits instead of spinning. The updater
reports its state the same way: loop on `Updater::state_changed(&seen)`.

### Plugins that need a call of their own

- **Safe Area** starts after the first render. `ThemedShell` in `src/app.rs`
  already does it, unconditionally, with its other hooks:
  `use_effect(|| { let _ = SafeArea::new().start(); });`.
- **Media** on desktop runs its script in the app's WebView, which the plugin
  cannot find by itself. A desktop build that uses `media` sets the page
  runner once in `main`, before launch:

  ```rust
  g3_native_plugins::Media::new().set_page_runner(|script| {
      dioxus::document::eval(script);
      Ok(())
  });
  ```

  Until then its calls answer `Err` on desktop. Android, iOS and the web need
  nothing.
- **Deep links and in-app purchases** have a `prepare()` worth calling first
  thing in `main`, since the link that opened the app, or a purchase finished
  while it was closed, can arrive during launch. The crate README has the
  details.

---

## Adding one

1. Add the feature to `g3-native-plugins` in `Cargo.toml`.
2. Declare any permission it needs in `Dioxus.toml` (`[permissions]`,
   `[ios]`, `[android]`) — the crate README says which. A missing declaration
   usually fails silently on Android and terminates the app on iOS.
3. Make the handle where you call it, as above.
4. Check `just check`, which builds every feature set, the server's included.
5. Test on a device or emulator. The web build tells you nothing about the
   native implementation.
