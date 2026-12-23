// `user_error_logged` records refusals without formatting private parser causes.
#[cfg_attr(
    feature = "server",
    allow(
        dead_code,
        reason = "Shared definitions are used by selected platform, server or test builds."
    )
)]
mod api_errors;

mod app;

mod auth;

mod components;

mod data_change;

mod db;

#[cfg(feature = "server")]
mod health;

mod server_url;

mod state;

mod updater;

#[cfg(feature = "server")]
mod telemetry;

use app::App;

cfg_if::cfg_if! { if #[cfg(feature = "server")] {

use std::sync::Arc;

use axum::middleware::{from_fn, from_fn_with_state};
use axum_session::{SessionConfig, SessionStore};
use axum_session_auth::AuthConfig;
use g3_auth::{AuthGuard, AuthSessionLayer, DbPool, DbPoolConfig, SessionLayer, SurrealSessionPool, lease_db, require_session};
use surrealdb::engine::remote::ws::Client;

use crate::app::Route;
use crate::auth::AppUser;
use crate::db::init_db_connection;

#[cfg(debug_assertions)]
use crate::db::sync_dev_schema;

pub use crate::auth::StateExtractor;

fn main() {
    // Release builds read the environment the deployment gives them; only
    // local development goes looking for a file.
    #[cfg(debug_assertions)]
    dotenvy::dotenv().ok();

    crate::telemetry::init();

    dioxus::serve(|| async move {
        // Startup failures name the step and the variables to check, never
        // the underlying error: `{error}` on an anyhow error prints only its
        // outermost context, which `init_db_connection` writes for each step.
        // The driver's own text stays out of the log (see telemetry.rs).
        // A pool of connections, sized by SURREALDB_POOL_MIN / SURREALDB_POOL_MAX
        // (default: one). Each request leases the least busy one (`lease_db`
        // below); another opens in the background when every one is busy.
        let pool_config = DbPoolConfig::from_env()
            .unwrap_or_else(|error| panic!("Invalid database pool settings: {error}"));
        let pool = DbPool::connect(pool_config, init_db_connection)
            .await
            .unwrap_or_else(|error| panic!("Failed to connect to SurrealDB: {error}"));
        // The connection that is never closed, for the health check.
        let db = pool.primary();

        // Debug builds keep the running database in step with
        // `database/schema` on every boot. Release builds deliberately do
        // not: a production schema change should be a reviewed rollout, not
        // a side effect of a deploy. See database/README.md.
        #[cfg(debug_assertions)]
        sync_dev_schema()
            .await
            .expect("Failed to synchronize the development database schema.");

        // Secure outside debug builds: production is served over HTTPS, and a
        // session cookie must never ride along on a plain-HTTP request.
        let session_config = SessionConfig::default()
            .with_cookie_path("/")
            .with_secure(!cfg!(debug_assertions));
        // Reload accounts so deletion or an AuthUser::FILTER change revokes
        // already-active devices instead of trusting the sliding user cache.
        let auth_config = AuthConfig::<String>::default().set_cache(false);
        let session_store = SessionStore::new(
            Some(SurrealSessionPool::new(pool.clone())),
            session_config,
        )
        .await
        .unwrap_or_else(|_| {
            panic!("Failed to create the session store: could not create or read its `sessions` table in SurrealDB. Check that SURREALDB_USER may define tables.")
        });

        // Signed-out page loads go to the splash; `#[public]` on `Route` and on
        // server functions marks what they may reach. Panics here, at startup,
        // if the splash itself is not public, since the redirect would loop.
        let auth_guard = AuthGuard::for_routes(Route::Splash {});

        // Layer order is bottom-up: a request passes through the CDN guard,
        // SessionLayer, AuthSessionLayer, then the auth guard, then reaches a
        // route. Each layer here depends on the one listed below it having
        // already run. The database reaches `StateExtractor` through
        // `lease_db`, which leases a pooled connection per request.
        let router = dioxus::server::router(App)
            .layer(from_fn_with_state(pool.clone(), lease_db::<Client>))
            .layer(from_fn_with_state(auth_guard, require_session::<AppUser, Client>))
            .layer(AuthSessionLayer::<AppUser, Client>::new(Some(pool.clone())).with_config(auth_config))
            .layer(SessionLayer::new(session_store))
            // Outside the session layer, so it sees (and drops) the cookie that
            // layer adds to a response marked `#[cache_shared(cdn = ..)]`, and
            // marks every other API response `private, no-cache`.
            .layer(g3_cache::cdn_cache_guard("/api"))
            // A server fault is logged here and the client gets only its code;
            // a refusal written for the user (`api_errors::user_error`) keeps its words.
            .layer(from_fn(api_errors::suppress_server_errors))
            .layer(from_fn(crate::telemetry::request_complete))
            // Merged, not layered, and merged last: `Router::layer` only wraps
            // routes registered before it, so probes reaching the app this way
            // skip the session and auth layers entirely. A health check should
            // not allocate a session row or get redirected to sign-in.
            .merge(crate::health::health_router(Arc::clone(&db)))
            // The page's server-call spans: also outside the session layers,
            // since signed-out pages make calls too. No account is in them.
            .merge(crate::telemetry::client_spans_router());

        Ok(router)
    });
}

}}

#[cfg(not(feature = "server"))]
fn main() {
    // Before launch, and before anything can make a request: a native build
    // has no cookie jar of its own, so without this the session cookie from
    // signing in never comes back on the next call.
    g3_auth::init();

    server_url::configure();
    // One trace per server call, reported to this app's server. The page's
    // platform: the hosted app's operating system, or web in a browser.
    #[cfg(any(feature = "web", feature = "hosted-page"))]
    {
        g3_telemetry::client::init(
            g3_telemetry::client::platform(dioxus::hosted::platform()),
            env!("CARGO_PKG_VERSION"),
        );
        dioxus::fullstack::set_request_hook(g3_telemetry::client::request_hook);
    }
    // Before launch too, so the update prompt finds the updater ready. Only
    // the sideloaded build has one.
    updater::configure();
    #[cfg(feature = "mobile")]
    dioxus::LaunchBuilder::new()
        .with_cfg(dioxus::mobile::Config::new().with_custom_head(app::native_head()))
        .launch(App);
    #[cfg(not(feature = "mobile"))]
    dioxus::launch(App);
}
