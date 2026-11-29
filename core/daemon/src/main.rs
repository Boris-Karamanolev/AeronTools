use std::sync::Arc;
use std::time::Duration;

use aeron_platform::AeronCore;
use tokio::sync::Notify;
use tracing::{info, warn};
use tracing_subscriber::EnvFilter;

/// How long requests in flight get to finish after a stop signal. Whatever is supervising the
/// daemon kills it soon after, so the preferences have to be on disk before then.
const DRAIN_TIMEOUT: Duration = Duration::from_secs(5);

#[tokio::main]
async fn main() {
    // `RUST_LOG` when it's set and valid, otherwise `info`.
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")))
        .init();

    let port = std::env::var("AERON_DAEMON_PORT")
        .ok()
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(47620);

    let core = AeronCore::new();
    let stop = Arc::new(Notify::new());
    let stopped = stop.clone();
    let mut server = tokio::spawn(aeron_daemon::serve_until(core.clone(), port, async move {
        stopped.notified().await;
    }));

    let failure = tokio::select! {
        // Only a failure ends the server before it's asked to stop: usually the port is taken.
        result = &mut server => match result {
            Ok(Ok(())) => None,
            Ok(Err(err)) => Some(err.to_string()),
            Err(err) => Some(err.to_string()),
        },
        () = stop_signal() => {
            info!("Stopping");
            stop.notify_one();
            if tokio::time::timeout(DRAIN_TIMEOUT, &mut server).await.is_err() {
                warn!("Requests were still in flight after {DRAIN_TIMEOUT:?}; stopping anyway");
            }
            None
        }
    };

    // Writes the preferences still waiting on their debounce, and lets go of keep-awake and the
    // devices.
    let _ = tokio::task::spawn_blocking(move || core.prepare_for_termination()).await;

    if let Some(err) = failure {
        eprintln!("aeron-daemon exited with error: {err}");
        std::process::exit(1);
    }
}

/// Resolves when the daemon is asked to stop: SIGTERM (systemd, Decky) or SIGINT (Ctrl-C).
#[cfg(unix)]
async fn stop_signal() {
    use tokio::signal::unix::{signal, SignalKind};
    let (mut terminate, mut interrupt) = match (signal(SignalKind::terminate()), signal(SignalKind::interrupt())) {
        (Ok(terminate), Ok(interrupt)) => (terminate, interrupt),
        (Err(err), _) | (_, Err(err)) => {
            warn!("Could not listen for stop signals: {err}");
            return std::future::pending().await;
        }
    };
    tokio::select! {
        _ = terminate.recv() => {}
        _ = interrupt.recv() => {}
    }
}

/// Resolves when the daemon is asked to stop: Ctrl-C, Ctrl-Break or its console closing.
#[cfg(windows)]
async fn stop_signal() {
    use tokio::signal::windows::{ctrl_break, ctrl_c, ctrl_close};
    let (mut interrupt, mut brk, mut close) = match (ctrl_c(), ctrl_break(), ctrl_close()) {
        (Ok(interrupt), Ok(brk), Ok(close)) => (interrupt, brk, close),
        (Err(err), _, _) | (_, Err(err), _) | (_, _, Err(err)) => {
            warn!("Could not listen for stop signals: {err}");
            return std::future::pending().await;
        }
    };
    tokio::select! {
        _ = interrupt.recv() => {}
        _ = brk.recv() => {}
        _ = close.recv() => {}
    }
}
