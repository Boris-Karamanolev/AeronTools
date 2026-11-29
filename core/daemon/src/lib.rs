//! Local HTTP JSON API for AeronTools (used by SteamOS Decky Loader plugin, CLI scripts,
//! and optional browser dashboard). Always binds to loopback `127.0.0.1`.

mod action;

use std::net::SocketAddr;

use aeron_platform::AeronCore;
use aeron_protocols::models::AppSnapshot;
use axum::extract::{Path, State};
use axum::http::StatusCode;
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
    ("/api/game-mode", "setGameMode"),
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

pub fn build_router(core: AeronCore) -> Router {
    // Loopback only, but a page on another site can still call 127.0.0.1 unless
    // the origin is restricted. Tauri uses IPC. Decky's Python backend has no Origin.
    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::predicate(|origin, _| {
            let Ok(origin) = origin.to_str() else {
                return false;
            };
            let rest = origin
                .strip_prefix("http://localhost")
                .or_else(|| origin.strip_prefix("http://127.0.0.1"));
            match rest {
                Some("") => true,
                Some(rest) if rest.starts_with(':') => {
                    rest[1..].chars().all(|c| c.is_ascii_digit())
                }
                _ => false,
            }
        }))
        .allow_methods(Any)
        .allow_headers(Any);

    routes().layer(cors).with_state(core)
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

pub async fn serve(core: AeronCore, port: u16) -> Result<(), std::io::Error> {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let listener = tokio::net::TcpListener::bind(addr).await?;
    info!("AeronTools local API listening on http://{addr}");
    axum::serve(listener, build_router(core)).await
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

async fn get_state(State(core): State<AeronCore>) -> Json<AppSnapshot> {
    Json(core.snapshot())
}

#[cfg(test)]
mod tests {
    use super::*;
    use aeron_protocols::models::{AppPreferences, GameModePolicy};
    use serde_json::json;

    /// A body each per-setting route accepts, as the Steam Deck panel and the desktop app send it.
    fn sample_body(kind: &str) -> Value {
        match kind {
            "setDisplayBrightness" | "setDisplayVolume" => json!({ "level": 0.4 }),
            "setDisplayMuted" => json!({ "muted": true }),
            "setDisplayInput" => json!({ "code": 17 }),
            "setCaffeine" => json!({ "active": true, "durationSeconds": null }),
            "setGameMode" => json!({ "policy": "forcedOn" }),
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
                "activeStage": 1, "dpi": 1600, "reportRateHz": 1000, "liftOffMm": 1,
                "motionSync": true, "angleSnapping": false,
            }),
            "setRazerDockLighting" => json!({ "brightness": 128 }),
            other => panic!("no sample body for {other}"),
        }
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
        assert!(matches!(decode(json!({ "type": "toggleGameModeForced" })), Ok(Action::ToggleGameModeForced)));
        assert!(matches!(
            decode(json!({ "type": "setDisplayBrightness", "displayId": "d", "level": 1 })),
            Ok(Action::SetDisplayBrightness { level, .. }) if level == 1.0
        ));
        assert!(matches!(
            decode(json!({ "type": "setGameMode", "policy": "automatic" })),
            Ok(Action::SetGameMode { policy: GameModePolicy::Automatic })
        ));
    }

    #[test]
    fn a_bad_body_is_an_error_not_a_panic() {
        assert!(Action::from_route("setDisplayBrightness", Some("d".into()), json!({})).is_err());
        assert!(Action::from_route("setDisplayBrightness", Some("d".into()), json!([1])).is_err());
        assert!(serde_json::from_value::<Action>(json!({ "type": "noSuchAction" })).is_err());
    }
}
