use crate::db::User;
#[cfg(feature = "server")]
use crate::telemetry::Traced;
use dioxus::prelude::*;

/// A handle nobody has to choose, and the name shown for it. The handle is
/// unique for good; the clock it used to come from repeats, and an account that
/// drew a taken one could not be created.
///
/// Server-only, like everything else the body of `sign_in_guest` touches: the
/// `#[post]` macro replaces that body with an HTTP call on client builds, so
/// anything it uses would otherwise be dead code there.
#[cfg(feature = "server")]
fn guest_name() -> (String, String) {
    let id = surrealdb_types::Uuid::new_v4().to_string().replace('-', "");
    let shown = id.bytes().fold(0_u64, |number, digit| {
        (number * 31 + u64::from(digit)) % 100_000_000
    });
    (format!("guest{id}"), format!("Guest {shown:08}"))
}

/// Creates a throwaway account and signs into it.
///
/// A real account from the first tap, so every downstream feature can assume
/// `session_user` exists instead of carrying a signed-out branch. Attaching
/// an email or an OAuth provider later fills in this same row rather than
/// creating a second one.
///
/// Public: signing in is what creates the session.
#[g3_auth::public]
#[post("/api/v1/sign_in_guest", crate::StateExtractor { db, auth_session, .. }: crate::StateExtractor)]
pub async fn sign_in_guest() -> Result<User> {
    use crate::db::CreateUser;
    use surrealdb_types::ToSql;

    let (handle, display_name) = guest_name();
    let user: User = db
        .create("user")
        .content(CreateUser {
            display_name,
            handle,
            ..CreateUser::default()
        })
        .traced("guest.sign_in_guest")
        .await?
        .ok_or_else(|| dioxus::CapturedError::msg("Failed to create a guest account."))?;

    auth_session.login_user(user.id.key.to_sql());
    auth_session.remember_user(true);

    Ok(user)
}

#[cfg(all(test, feature = "server"))]
mod tests {
    use super::*;

    #[test]
    fn many_guests_get_handles_of_their_own() {
        let handles: std::collections::HashSet<_> = (0..20_000).map(|_| guest_name().0).collect();
        assert_eq!(handles.len(), 20_000);
        let (handle, shown) = guest_name();
        assert_eq!(handle.len(), "guest".len() + 32, "{handle}");
        assert_eq!(shown.len(), "Guest 12345678".len(), "{shown}");
    }
}
