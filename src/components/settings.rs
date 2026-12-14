use crate::{
    app::Route,
    auth::{delete_account, sign_out},
    components::{
        AppUpdates,
        shared::{confirm_destructive, error_message},
    },
    db::{AppearanceMode, ColorScheme},
    state::AppState,
};
use dioxus::prelude::*;
use dioxus_icons::lucide::{ClipboardCopy, ExternalLink, FileText, Share2, Shield};
use g3_ui::{
    Button, ButtonExpand, ButtonFill, Card, Color, Item, ItemDetail, List, ListLines, ListVariant,
    SegmentButton, SegmentGroup, Stack, Text, TextTone, use_alert, use_toast,
};

/// Appearance, native-plugin demos, the account, and app updates.
///
/// The appearance controls are the interesting part: they drive both g3-ui's
/// component mode and g3-route-transitions' motion language from one place
/// (see `AppState::set_appearance`), so switching to Material restyles every
/// component *and* changes how the next navigation animates.
#[component]
pub fn Settings() -> Element {
    rsx! {
        Stack {
            Appearance {}
            NativePluginDemos {}
            Account {}
            // Empty outside the sideloaded build.
            AppUpdates {}
            Legal {}
        }
    }
}

/// Split out so a theme change re-renders these controls, not the account
/// card and the plugin demos beside them.
///
/// Both groups show `AppState`'s own signals and only report a pick
/// (`defer_selection`): `set_appearance` applies and saves it, so there is no
/// second copy here to fall out of step with a preference loaded later.
/// A change grows over the page in a circle from the click.
#[component]
fn Appearance() -> Element {
    let app_state = use_context::<AppState>();
    let mut origin = use_signal(|| None::<(f64, f64)>);
    let choose = move |appearance: AppearanceMode, scheme: ColorScheme| {
        spawn(async move {
            let mut app_state = app_state;
            g3_ui::reveal_theme(origin(), move || {
                app_state.set_appearance(appearance, scheme)
            })
            .await;
        });
    };

    rsx! {
        Card { title: "Appearance",
            div {
                onpointerdown: move |e| {
                    let p = e.client_coordinates();
                    origin.set(Some((p.x, p.y)));
                },
                Stack {
                    Text { tone: TextTone::Secondary,
                        "iOS and Material are Ionic's two modes. Switching restyles every component "
                        "and changes how the next screen animates in. Auto follows the device."
                    }
                    SegmentGroup {
                        value: app_state.appearance,
                        label: "Style",
                        defer_selection: true,
                        onchange: move |appearance: AppearanceMode| {
                            choose(appearance, *app_state.color_scheme.peek());
                        },
                        SegmentButton { value: AppearanceMode::Auto, "Auto" }
                        SegmentButton { value: AppearanceMode::Ios, "iOS" }
                        SegmentButton { value: AppearanceMode::Md, "Material" }
                    }
                    SegmentGroup {
                        value: app_state.color_scheme,
                        label: "Theme",
                        defer_selection: true,
                        onchange: move |scheme: ColorScheme| {
                            choose(*app_state.appearance.peek(), scheme);
                        },
                        SegmentButton { value: ColorScheme::Auto, "Auto" }
                        SegmentButton { value: ColorScheme::Dark, "Dark" }
                        SegmentButton { value: ColorScheme::Light, "Light" }
                    }
                }
            }
        }
    }
}

#[component]
fn Account() -> Element {
    let mut app_state = use_context::<AppState>();
    let navigator = use_navigator();
    let toast = use_toast();
    let alerts = use_alert();

    let sign_out_clicked = move |_| async move {
        if !confirm_destructive(
            alerts,
            "Sign out?",
            "This guest account and its notes will not be recoverable.",
            "Sign out",
        )
        .await
        {
            return;
        }
        // On a failure the session is still live, and the splash would only
        // send the user straight back into the app, so say so and stay.
        if let Err(error) = sign_out().await {
            toast.error(format!("Could not sign out: {}", error_message(&error)));
            return;
        }
        // Clearing `user` before navigating, so no screen renders for a
        // frame against an account the server has already forgotten. The
        // splash then re-asks and routes onward.
        app_state.user.set(None);
        navigator.push(Route::Splash {});
    };

    let delete_clicked = move |_| async move {
        if !confirm_destructive(
            alerts,
            "Delete your account?",
            "Your account and every note in it are removed for good. This cannot be undone.",
            "Delete account",
        )
        .await
        {
            return;
        }
        match delete_account().await {
            Ok(()) => {
                // A phone keeps the session cookie in its own jar (Keychain,
                // Keystore), out of the server's reach. The account and its
                // sessions are already gone, so a failure here leaves only a
                // dead cookie: report it in the log, not to the user.
                if let Err(error) = g3_auth::forget_native_session() {
                    dioxus::logger::tracing::warn!(
                        "could not clear the native session cookie: {error}"
                    );
                }
                app_state.user.set(None);
                toast.show("Account deleted.");
                // `replace`: the page this entry points at belonged to an
                // account that no longer exists.
                navigator.replace(Route::Splash {});
            }
            Err(error) => {
                toast.error(format!(
                    "Could not delete the account: {}",
                    error_message(&error)
                ));
            }
        }
    };

    let user = app_state.user.read();
    let handle = user
        .as_ref()
        .map(|user| user.handle.as_str())
        .unwrap_or_default();

    rsx! {
        Card { title: "Account",
            List { variant: ListVariant::EdgeToEdge, lines: ListLines::Inset,
                Item { label: "Signed in as", metadata: handle }
                Item {
                    label: "Sign out",
                    detail: ItemDetail::Hide,
                    onclick: sign_out_clicked,
                }
            }
        }

        Button {
            fill: ButtonFill::Outline,
            color: Color::Danger,
            expand: ButtonExpand::Block,
            onclick: delete_clicked,
            "Delete account"
        }
    }
}

/// The privacy policy, read when `dx` builds the app: set `PRIVACY_POLICY_URL`
/// in its environment or in `.env` (`build.rs`). Apple requires a link to it
/// inside the app (guideline 5.1.1(i)), and both stores want the same URL in
/// the listing. See docs/mobile.md, "Releasing".
const PRIVACY_POLICY_URL: Option<&str> = option_env!("PRIVACY_POLICY_URL");

/// The terms of use, read the same way from `TERMS_URL`.
const TERMS_URL: Option<&str> = option_env!("TERMS_URL");

/// A configured link, or `None` for an unset or empty one.
fn legal_link(url: Option<&'static str>) -> Option<&'static str> {
    url.map(str::trim).filter(|url| !url.is_empty())
}

/// Links to the privacy policy and terms, each shown when configured.
///
/// Both builds read the same compile-time values, so the server and the
/// hydrating client agree on whether a row exists; only the open is gated.
#[component]
fn Legal() -> Element {
    #[cfg(any(
        all(feature = "web", target_arch = "wasm32"),
        target_os = "android",
        target_os = "ios"
    ))]
    let toast = use_toast();

    #[cfg(any(
        all(feature = "web", target_arch = "wasm32"),
        target_os = "android",
        target_os = "ios"
    ))]
    let plugins = use_context::<g3_native_plugins::NativePlugins>();

    let privacy = legal_link(PRIVACY_POLICY_URL);
    let terms = legal_link(TERMS_URL);
    if privacy.is_none() && terms.is_none() {
        return rsx! {};
    }

    // In the system browser, not the app's webview: a page there would
    // replace the app, with no way back.
    let open = move |url: &'static str| {
        cfg_if::cfg_if! { if #[cfg(any(all(feature = "web", target_arch = "wasm32"), target_os = "android", target_os = "ios"))] {
            if let Err(error) = plugins.external_url.open(url) {
                toast.error(format!("Could not open the browser: {error}"));
            }
        } else {
            let _ = url;
        }}
    };

    rsx! {
        Card { title: "Legal",
            List { variant: ListVariant::EdgeToEdge, lines: ListLines::Inset,
                if let Some(url) = privacy {
                    Item {
                        start: rsx! { Shield { size: 20 } },
                        label: "Privacy policy",
                        onclick: move |_| open(url),
                    }
                }
                if let Some(url) = terms {
                    Item {
                        start: rsx! { FileText { size: 20 } },
                        label: "Terms of use",
                        onclick: move |_| open(url),
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::legal_link;

    #[test]
    fn an_unset_or_blank_legal_link_shows_no_row() {
        assert_eq!(legal_link(None), None);
        assert_eq!(legal_link(Some("  ")), None);
        assert_eq!(
            legal_link(Some(" https://example.com/privacy ")),
            Some("https://example.com/privacy")
        );
    }
}

/// Exercises g3-native-plugins.
///
/// Note what is and is not gated. The `use_context` line and the plugin calls
/// are behind `cfg`, because `NativePlugins` only exists on targets that have
/// a client — the server build is an ordinary host binary. **The rendered
/// tree is not gated**, and must not be: the server renders the HTML the WASM
/// then hydrates, so a tree that differs between the two breaks hydration in
/// ways that surface as unrelated event handlers going dead. Gate the call,
/// never the markup.
///
/// Within the client targets nothing is gated, because a plugin with no
/// implementation for the current platform compiles to an inert no-op rather
/// than a build error. "Compiles everywhere" is not "works everywhere",
/// though: check the table in docs/native-plugins.md before relying on one.
#[component]
fn NativePluginDemos() -> Element {
    #[cfg(any(
        all(feature = "web", target_arch = "wasm32"),
        target_os = "android",
        target_os = "ios"
    ))]
    let toast = use_toast();

    #[cfg(any(
        all(feature = "web", target_arch = "wasm32"),
        target_os = "android",
        target_os = "ios"
    ))]
    let plugins = use_context::<g3_native_plugins::NativePlugins>();

    rsx! {
        Card { title: "Native plugins",
            Text { tone: TextTone::Secondary, "The same calls on web, Android, and iOS." }
            List { variant: ListVariant::EdgeToEdge, lines: ListLines::Inset,
                Item {
                    start: rsx! { ClipboardCopy { size: 20 } },
                    label: "Copy text",
                    description: "To the system clipboard",
                    detail: ItemDetail::Hide,
                    onclick: move |_| {
                        cfg_if::cfg_if! { if #[cfg(any(all(feature = "web", target_arch = "wasm32"), target_os = "android", target_os = "ios"))] {
                            let clipboard = plugins.clipboard;
                            spawn(async move {
                                match clipboard.copy_to_clipboard("Sent from the g3 stack".to_string()).await {
                                    Ok(()) => { toast.success("Copied to clipboard."); }
                                    Err(error) => { toast.error(format!("Clipboard unavailable: {error}")); }
                                }
                            });
                        }}
                    },
                }
                Item {
                    start: rsx! { Share2 { size: 20 } },
                    label: "Share",
                    description: "Opens the share sheet",
                    detail: ItemDetail::Hide,
                    onclick: move |_| {
                        cfg_if::cfg_if! { if #[cfg(any(all(feature = "web", target_arch = "wasm32"), target_os = "android", target_os = "ios"))] {
                            // Browsers without Web Share return an error rather
                            // than doing nothing, so the app can say so.
                            let clipboard = plugins.clipboard;
                            spawn(async move {
                                if let Err(error) = clipboard.share("Built on the g3 stack".to_string()).await {
                                    toast.error(format!("Sharing unavailable here: {error}"));
                                }
                            });
                        }}
                    },
                }
                Item {
                    start: rsx! { ExternalLink { size: 20 } },
                    label: "Open the Dioxus docs",
                    description: "In the system browser",
                    detail: ItemDetail::Hide,
                    onclick: move |_| {
                        cfg_if::cfg_if! { if #[cfg(any(all(feature = "web", target_arch = "wasm32"), target_os = "android", target_os = "ios"))] {
                            if let Err(error) = plugins.external_url.open("https://dioxuslabs.com/learn/0.7/") {
                                toast.error(format!("Could not open the browser: {error}"));
                            }
                        }}
                    },
                }
            }
        }
    }
}
