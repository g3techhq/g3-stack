# Native plugins

[`g3-native-plugins`](https://github.com/g3techhq/g3-native-plugins) is how a
Dioxus app reaches what a WebView cannot: the share sheet, the keychain, Sign in
with Apple, system Back. One call site serves web, Android, and iOS.

---

## Enabling a plugin

Each plugin is a Cargo feature. The template enables four:

```toml
g3-native-plugins = { version = "0.4.4", features = ["back-button", "clipboard", "external-url", "safe-area"] }
```

| Feature | Android | iOS | Web | What it does |
| --- | --- | --- | --- | --- |
| `back-button` | yes | yes | — | System Back and the iOS edge swipe. Wired to navigation already; see [navigation.md](navigation.md) |
| `clipboard` | yes | yes | yes | Copy, and the native share sheet (Web Share in a browser) |
| `external-url` | yes | yes | yes | Open a URL in the system browser |
| `safe-area` | yes | — | — | Keeps the header and tab bar clear of Android's status and gesture bars, which older WebViews leave at 0 for `env(safe-area-inset-*)`. Started by the provider; also hides the bars (`set_bars_hidden`). iOS and browsers report `env()` correctly |
| `storage` | yes | yes | yes\* | Key-value storage in the Keystore / Keychain. \*`localStorage` on web, **unencrypted** |
| `auth` | yes | yes | — | Google Sign-In (Android), Sign in with Apple (iOS) |
| `deep-links` | yes | yes | — | Receive the URL a universal link or App Link opened the app with |
| `geolocation` | yes | yes | — | Position requests and the permission prompt. On web, use `navigator.geolocation` |
| `camera-microphone` | yes | yes | — | Permission state and prompts around `getUserMedia` |
| `media` | yes | yes | — | Background playback, lock-screen controls, picture-in-picture |
| `in-app-purchases` | yes | yes | — | StoreKit 2 and Play Billing: products, purchases, subscriptions, restore |
| `notifications` | yes | yes | — | Local notifications, shown now or scheduled, with buttons, replies and Android channels |
| `push-notifications` | yes | yes | — | APNs and Firebase Cloud Messaging: tokens, messages and taps. Needs a Firebase project on Android |
| `updater` | yes | yes | — | Updates the installed app from signed releases: an APK (with `updater-install`), desktop installers, iOS ad hoc builds. The template's `sideload` feature wires it up; see [deployment.md](deployment.md#in-app-updates) |

"—" means the calls compile and do nothing. **A plugin never fails the build on
a platform it does not support**, which is what lets one dependency line serve
every target — and also means an unsupported platform shows up as nothing
happening, not as an error. Check this table first.

The crate README has the details for each: required `Dioxus.toml` permissions,
provisioning, and the platform differences each one surfaces.

---

## Calling one

`NativePluginsProvider` is already mounted in `src/app.rs`. Get the handles from
context and call through them. Each field is a plain `Copy` handle with `&self`
methods; a call that waits for the platform is an `async fn`, so copy the handle
out and await it in a task:

```rust
let plugins = use_context::<g3_native_plugins::NativePlugins>();
let clipboard = plugins.clipboard;
spawn(async move {
    let _ = clipboard.copy_to_clipboard("Hello".to_string()).await;
});
```

### The cfg pattern, and why it matters

`NativePlugins` only exists on targets with a client. The **server** build is an
ordinary host binary and has no such context, yet it renders every component to
HTML. So the context lookup and the call are gated; **the markup is not**:

```rust
#[component]
fn ShareButton() -> Element {
    #[cfg(any(all(feature = "web", target_arch = "wasm32"), target_os = "android", target_os = "ios"))]
    let plugins = use_context::<g3_native_plugins::NativePlugins>();

    rsx! {
        Button {
            onclick: move |_| {
                cfg_if::cfg_if! { if #[cfg(any(all(feature = "web", target_arch = "wasm32"), target_os = "android", target_os = "ios"))] {
                    let clipboard = plugins.clipboard;
                    spawn(async move {
                        let _ = clipboard.share("Built on the g3 stack".to_string()).await;
                    });
                }}
            },
            "Share"
        }
    }
}
```

Never wrap the `rsx!` itself in `cfg`. The server renders HTML that the WASM
client then hydrates, and a tree that differs between the two breaks hydration
in a way that surfaces as unrelated event handlers silently doing nothing.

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
let auth = plugins.auth;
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
    let deep_links = plugins.deep_links;
    while let Ok(url) = deep_links.next_link().await {
        // Navigate.
    }
});
```

Where the plugin has nothing (the web, desktop) a request fails at once and a
stream never yields, so the loop waits instead of spinning. The updater
reports its state the same way: loop on `Updater::state_changed(&seen)`.

---

## Adding one

1. Add the feature to `g3-native-plugins` in `Cargo.toml`.
2. Declare any permission it needs in `Dioxus.toml` (`[permissions]`,
   `[ios]`, `[android]`) — the crate README says which. A missing declaration
   usually fails silently on Android and terminates the app on iOS.
3. Call it with the cfg pattern above.
4. Check `just check`, which builds the server feature set too: a plugin call
   that is not gated is a server compile error.
5. Test on a device or emulator. The web build tells you nothing about the
   native implementation.
