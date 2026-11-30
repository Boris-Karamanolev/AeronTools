//! Local HTTP JSON API for AeronTools (used by SteamOS Decky Loader plugin, CLI scripts,
//! and optional browser dashboard). Always binds to loopback `127.0.0.1`.

mod action;

use std::future::Future;
use std::net::SocketAddr;

use aeron_platform::AeronCore;
use aeron_protocols::models::AppSnapshot;
use axum::extract::{Path, Request, State};
use axum::http::header::{HOST, ORIGIN};
use axum::http::{HeaderValue, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::Value;
use tower_http::cors::{AllowOrigin, Any, CorsLayer};
use tracing::info;

pub use action::{apply, Action};

/// The per-setting routes and the action each one's body decodes into. The Steam Deck panel
/// posts to these; `/api/action` takes any action whole.
const ROUTES: &[(&str, &str)] = &[
    ("/api/displays/:id/brightness", "setDisplayBrightness"),
    ("/api/displays/:id/volume", "setDisplayVolume"),
    ("/api/displays/:id/mute", "setDisplayMuted"),
    ("/api/displays/:id/input", "setDisplayInput"),
    ("/api/caffeine", "setCaffeine"),
    ("/api/preferences", "updatePreferences"),
    ("/api/accessories/mx-master/dpi", "setMxMasterDpi"),
    ("/api/accessories/mx-master/smart-shift", "setMxMasterSmartShift"),
    ("/api/accessories/logitech-g/dpi", "setLogitechGDpi"),
    ("/api/accessories/logitech-g/report-rate", "setLogitechGReportRate"),
    ("/api/accessories/logitech-g/triggers", "setLogitechGTriggers"),
    ("/api/accessories/mx-keyboard/backlight", "setMxKeyboardBacklight"),
    ("/api/accessories/mx-keyboard/fn-inversion", "setMxKeyboardFnInversion"),
    ("/api/accessories/g-keyboard/lighting", "setGKeyboardLighting"),
    ("/api/accessories/keychron", "setKeychronSettings"),
    ("/api/accessories/razer-dock", "setRazerDockLighting"),
];

/// The router for the API bound to `port` on loopback, behind the guard against other websites.
pub fn build_router(core: AeronCore, port: u16) -> Router {
    protect(routes(), port).with_state(core)
}

/// Wraps `router` so only local callers reach it. Binding to loopback keeps other machines out,
/// but not the user's own browser, which any website can point at 127.0.0.1:
///
/// - A page on another site can send a request here. CORS only stops it reading the answer, so a
///   request that carries a foreign `Origin` is refused before it does anything.
/// - A DNS-rebinding page gets its own hostname to resolve to 127.0.0.1, which makes the request
///   same-origin as far as the browser is concerned. Its `Host` still names that hostname, so a
///   request whose `Host` isn't this API's own loopback address is refused.
///
/// A caller that isn't a browser sends no `Origin` and passes, as Decky's Python backend does.
/// The CORS layer stays for a dashboard served from localhost.
fn protect<S: Clone + Send + Sync + 'static>(router: Router<S>, port: u16) -> Router<S> {
    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::predicate(|origin, _| is_local_origin(origin)))
        .allow_methods(Any)
        .allow_headers(Any);

    router
        .layer(cors)
        .layer(middleware::from_fn(move |request: Request, next: Next| refuse_foreign_callers(port, request, next)))
}

async fn refuse_foreign_callers(port: u16, request: Request, next: Next) -> Response {
    // HTTP/1.1 names the target in `Host`; HTTP/2 puts it in the request URI instead.
    let host = match request.headers().get(HOST) {
        Some(host) => host.to_str().ok(),
        None => request.uri().authority().map(|authority| authority.as_str()),
    };
    if !host.is_some_and(|host| is_own_host(host, port)) {
        return (StatusCode::FORBIDDEN, "Host is not this API's loopback address").into_response();
    }
    // Every `Origin` has to pass, so a request can't slip a second one past the check.
    if !request.headers().get_all(ORIGIN).iter().all(is_local_origin) {
        return (StatusCode::FORBIDDEN, "Origin is not a localhost page").into_response();
    }
    next.run(request).await
}

/// Whether `host` is this API's own address: `127.0.0.1` or `localhost` with the bound port. The
/// port may be left out only where HTTP leaves it out, on port 80.
fn is_own_host(host: &str, port: u16) -> bool {
    let (name, host_port) = match host.rsplit_once(':') {
        Some((name, host_port)) => (name, host_port.parse::<u16>().ok()),
        None => (host, Some(80)),
    };
    host_port == Some(port) && (name == "127.0.0.1" || name.eq_ignore_ascii_case("localhost"))
}

/// Whether `origin` is an `http://localhost` or `http://127.0.0.1` page, on any port.
fn is_local_origin(origin: &HeaderValue) -> bool {
    let Ok(origin) = origin.to_str() else {
        return false;
    };
    let rest = origin
        .strip_prefix("http://localhost")
        .or_else(|| origin.strip_prefix("http://127.0.0.1"));
    match rest {
        Some("") => true,
        Some(rest) if rest.starts_with(':') => rest[1..].chars().all(|c| c.is_ascii_digit()),
        _ => false,
    }
}

fn routes() -> Router<AeronCore> {
    let mut router = Router::new()
        .route("/api/health", get(|| async { "ok" }))
        .route("/api/state", get(get_state))
        // Takes no body, so a caller may post it bare.
        .route("/api/refresh", post(|State(core): State<AeronCore>| run(core, Ok(Action::Refresh))))
        .route(
            "/api/action",
            post(|State(core): State<AeronCore>, Json(body): Json<Value>| {
                run(core, serde_json::from_value(body).map_err(|err| err.to_string()))
            }),
        );
    for &(path, kind) in ROUTES {
        let handler = if path.contains("/:id/") {
            post(move |State(core): State<AeronCore>, Path(id): Path<String>, Json(body): Json<Value>| {
                run(core, Action::from_route(kind, Some(id), body))
            })
        } else {
            post(move |State(core): State<AeronCore>, Json(body): Json<Value>| {
                run(core, Action::from_route(kind, None, body))
            })
        };
        router = router.route(path, handler);
    }
    router
}

/// Serves the API on loopback until the listener fails.
pub async fn serve(core: AeronCore, port: u16) -> Result<(), std::io::Error> {
    serve_until(core, port, std::future::pending()).await
}

/// Serves the API on loopback until `shutdown` resolves, then stops taking connections and
/// returns once the requests in flight have been answered.
pub async fn serve_until(
    core: AeronCore,
    port: u16,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> Result<(), std::io::Error> {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let listener = tokio::net::TcpListener::bind(addr).await?;
    // The port actually bound, which is what a caller's `Host` names. It differs from `port`
    // when that is 0.
    let addr = listener.local_addr()?;
    info!("AeronTools local API listening on http://{addr}");
    axum::serve(listener, build_router(core, addr.port()))
        .with_graceful_shutdown(shutdown)
        .await
}

type Reply = Result<Json<AppSnapshot>, (StatusCode, String)>;

/// Applies a decoded action on a blocking thread and answers with the state after it. A body
/// that doesn't decode is the caller's error (422); a change the OS refuses is ours (500).
async fn run(core: AeronCore, action: Result<Action, String>) -> Reply {
    let action = action.map_err(|err| (StatusCode::UNPROCESSABLE_ENTITY, err))?;
    tokio::task::spawn_blocking(move || apply(&core, action))
        .await
        .expect("aeron-daemon blocking task panicked")
        .map(Json)
        .map_err(|err| (StatusCode::INTERNAL_SERVER_ERROR, err))
}

/// The snapshot takes the engine's lock, which a hardware scan can hold for seconds, and reads
/// the sensors, so it runs on a blocking thread like the actions do.
async fn get_state(State(core): State<AeronCore>) -> Json<AppSnapshot> {
    let snapshot = tokio::task::spawn_blocking(move || core.snapshot())
        .await
        .expect("aeron-daemon blocking task panicked");
    Json(snapshot)
}

#[cfg(test)]
mod tests {
    use super::*;
    use aeron_protocols::models::AppPreferences;
    use serde_json::json;

    /// A body each per-setting route accepts, as the Steam Deck panel and the desktop app send it.
    fn sample_body(kind: &str) -> Value {
        match kind {
            "setDisplayBrightness" | "setDisplayVolume" => json!({ "level": 0.4 }),
            "setDisplayMuted" => json!({ "muted": true }),
            "setDisplayInput" => json!({ "code": 17 }),
            "setCaffeine" => json!({ "active": true, "durationSeconds": null }),
            "updatePreferences" => serde_json::to_value(AppPreferences::default()).unwrap(),
            "setMxMasterDpi" | "setLogitechGDpi" => json!({ "dpi": 1600 }),
            "setMxMasterSmartShift" => {
                json!({ "wheelMode": "ratchet", "smartShiftEnabled": true, "threshold": 12 })
            }
            "setLogitechGReportRate" => json!({ "hz": 1000 }),
            "setLogitechGTriggers" => json!({ "actuation": 5, "rapidTrigger": 0, "haptics": 2 }),
            "setMxKeyboardBacklight" => {
                json!({ "enabled": true, "autoBrightness": false, "level": 4, "effect": "staticLight" })
            }
            "setMxKeyboardFnInversion" => json!({ "standardFn": true }),
            "setGKeyboardLighting" => json!({
                "brightness": 80,
                "lighting": { "effect": "fixed", "color": { "red": 1, "green": 2, "blue": 3 }, "speed": 5 },
            }),
            "setKeychronSettings" => json!({
                "dpi": 1600, "reportRateHz": 1000, "liftOffMm": 1, "motionSync": true, "angleSnapping": false,
            }),
            "setRazerDockLighting" => json!({ "brightness": 128 }),
            other => panic!("no sample body for {other}"),
        }
    }

    /// The status the guarded API on port 47620 answers a request with. The routes stand in for
    /// the real ones, which need an engine: a read, and the action that takes no body.
    async fn status_of(method: &str, path: &str, headers: &[(&str, &str)]) -> StatusCode {
        use tower::ServiceExt;
        let router: Router = protect(
            Router::new()
                .route("/api/state", get(|| async { "state" }))
                .route("/api/refresh", post(|| async { "refreshed" })),
            47620,
        );
        let mut request = Request::builder().method(method).uri(path);
        for &(name, value) in headers {
            request = request.header(name, value);
        }
        let request = request.body(axum::body::Body::empty()).unwrap();
        router.oneshot(request).await.unwrap().status()
    }

    #[tokio::test]
    async fn a_request_for_another_host_is_refused() {
        // A DNS-rebinding page: its own hostname, resolved to 127.0.0.1.
        for host in ["evil.example:47620", "evil.example", "127.0.0.1:1", "127.0.0.1", "localhost.evil.example:47620"] {
            assert_eq!(status_of("GET", "/api/state", &[("host", host)]).await, StatusCode::FORBIDDEN, "{host}");
            assert_eq!(status_of("POST", "/api/refresh", &[("host", host)]).await, StatusCode::FORBIDDEN, "{host}");
        }
        // No Host at all.
        assert_eq!(status_of("GET", "/api/state", &[]).await, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn a_request_from_another_site_is_refused() {
        for origin in ["https://evil.example", "http://localhost.evil.example", "http://127.0.0.1.evil.example:80", "null"] {
            let headers = [("host", "127.0.0.1:47620"), ("origin", origin)];
            assert_eq!(status_of("GET", "/api/state", &headers).await, StatusCode::FORBIDDEN, "{origin}");
            // The bodyless action any page could otherwise post blind.
            assert_eq!(status_of("POST", "/api/refresh", &headers).await, StatusCode::FORBIDDEN, "{origin}");
        }
        // A local origin doesn't excuse a foreign one beside it.
        let both = [("host", "127.0.0.1:47620"), ("origin", "http://localhost"), ("origin", "https://evil.example")];
        assert_eq!(status_of("POST", "/api/refresh", &both).await, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn a_request_without_an_origin_is_served() {
        // Decky's Python backend, and command-line callers.
        for host in ["127.0.0.1:47620", "localhost:47620", "LOCALHOST:47620"] {
            assert_eq!(status_of("GET", "/api/state", &[("host", host)]).await, StatusCode::OK, "{host}");
            assert_eq!(status_of("POST", "/api/refresh", &[("host", host)]).await, StatusCode::OK, "{host}");
        }
    }

    #[tokio::test]
    async fn a_request_from_a_localhost_page_is_served() {
        for origin in ["http://localhost:1420", "http://localhost", "http://127.0.0.1:47620"] {
            let headers = [("host", "127.0.0.1:47620"), ("origin", origin)];
            assert_eq!(status_of("GET", "/api/state", &headers).await, StatusCode::OK, "{origin}");
            assert_eq!(status_of("POST", "/api/refresh", &headers).await, StatusCode::OK, "{origin}");
        }
        // Its preflight is answered too.
        let preflight = [
            ("host", "127.0.0.1:47620"),
            ("origin", "http://localhost:1420"),
            ("access-control-request-method", "POST"),
        ];
        assert_eq!(status_of("OPTIONS", "/api/refresh", &preflight).await, StatusCode::OK);
    }

    #[test]
    fn the_port_may_be_left_out_of_the_host_only_on_port_80() {
        assert!(is_own_host("127.0.0.1", 80));
        assert!(is_own_host("localhost:80", 80));
        assert!(!is_own_host("localhost", 8080));
        assert!(!is_own_host("[::1]:80", 80));
    }

    #[test]
    fn the_routes_register_without_a_conflict() {
        // axum panics here on a bad or repeated path.
        let _ = routes();
    }

    #[test]
    fn every_route_decodes_its_body() {
        for &(path, kind) in ROUTES {
            let id = path.contains("/:id/").then(|| "display-1".to_string());
            if let Err(err) = Action::from_route(kind, id, sample_body(kind)) {
                panic!("{path} ({kind}): {err}");
            }
        }
    }

    #[test]
    fn a_display_route_takes_the_display_from_its_path() {
        let action = Action::from_route("setDisplayInput", Some("dell/1".into()), json!({ "code": 15 }));
        assert!(matches!(
            action,
            Ok(Action::SetDisplayInput { display_id, code: 15 }) if display_id == "dell/1"
        ));
    }

    #[test]
    fn the_keyboard_backlight_fills_in_fields_an_older_panel_leaves_out() {
        let action = Action::from_route("setMxKeyboardBacklight", None, sample_body("setMxKeyboardBacklight"));
        assert!(matches!(
            action,
            Ok(Action::SetMxKeyboardBacklight { battery_saving: false, duration_seconds: 60, level: 4, .. })
        ));
    }

    #[test]
    fn the_keychron_settings_ignore_the_stage_an_older_panel_still_sends() {
        let body = json!({
            "activeStage": 3, "dpi": 3200, "reportRateHz": 1000, "liftOffMm": 1,
            "motionSync": true, "angleSnapping": false,
        });
        assert!(matches!(
            Action::from_route("setKeychronSettings", None, body),
            Ok(Action::SetKeychronSettings { dpi: 3200, report_rate_hz: 1000, .. })
        ));
    }

    #[test]
    fn caffeine_and_dock_lighting_take_missing_fields_as_none() {
        assert!(matches!(
            Action::from_route("setCaffeine", None, json!({ "active": false })),
            Ok(Action::SetCaffeine { active: false, duration_seconds: None })
        ));
        assert!(matches!(
            Action::from_route("setRazerDockLighting", None, json!({ "brightness": 128 })),
            Ok(Action::SetRazerDockLighting { brightness: Some(128), lighting: None })
        ));
    }

    #[test]
    fn preferences_keep_every_field_through_an_action() {
        let prefs = AppPreferences { launch_at_login: true, low_battery_threshold: 25, ..Default::default() };
        let action = Action::from_route("updatePreferences", None, serde_json::to_value(&prefs).unwrap());
        assert!(matches!(action, Ok(Action::UpdatePreferences(decoded)) if decoded == prefs));
    }

    #[test]
    fn a_whole_action_decodes_as_the_desktop_app_sends_it() {
        let decode = |value: Value| serde_json::from_value::<Action>(value);
        assert!(matches!(decode(json!({ "type": "refresh" })), Ok(Action::Refresh)));
        assert!(matches!(decode(json!({ "type": "toggleCaffeine" })), Ok(Action::ToggleCaffeine)));
        assert!(matches!(
            decode(json!({ "type": "setDisplayBrightness", "displayId": "d", "level": 1 })),
            Ok(Action::SetDisplayBrightness { level, .. }) if level == 1.0
        ));
    }

    #[test]
    fn a_bad_body_is_an_error_not_a_panic() {
        assert!(Action::from_route("setDisplayBrightness", Some("d".into()), json!({})).is_err());
        assert!(Action::from_route("setDisplayBrightness", Some("d".into()), json!([1])).is_err());
        assert!(serde_json::from_value::<Action>(json!({ "type": "noSuchAction" })).is_err());
        // Game Mode is the Mac app's alone, so the API has no action for it.
        assert!(serde_json::from_value::<Action>(json!({ "type": "setGameMode", "policy": "forcedOn" })).is_err());
        assert!(Action::from_route("setGameMode", None, json!({ "policy": "forcedOn" })).is_err());
    }
}
