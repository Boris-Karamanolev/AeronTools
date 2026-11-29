//! `AeronCore` Game Mode: the policy setters and the briefly cached state.

use std::time::{Duration, Instant};

use aeron_protocols::models::{GameModePolicy, GameModeState};

use super::{AeronCore, InnerState};

const GAME_MODE_CACHE_TTL: Duration = Duration::from_secs(10);

impl AeronCore {
    /// Sets the Game Mode policy and returns the resulting state.
    pub fn set_game_mode(&self, policy: GameModePolicy) -> Result<GameModeState, String> {
        let mut guard = self.inner.lock().expect("AeronCore mutex poisoned");
        let state = guard.backend.set_game_mode_policy(policy)?;
        guard.cached_game_mode = Some((Instant::now(), state.clone()));
        Ok(state)
    }

    /// The Game Mode state. Reading it can run a helper process, so it is cached briefly unless
    /// `refresh` asks for a fresh read (e.g. when a menu opens).
    pub fn game_mode_state(&self, refresh: bool) -> GameModeState {
        let mut guard = self.inner.lock().expect("AeronCore mutex poisoned");
        if refresh {
            guard.cached_game_mode = None;
        }
        Self::game_mode(&mut guard)
    }

    /// Switches between forced on and automatic.
    pub fn toggle_game_mode_forced(&self) -> Result<GameModeState, String> {
        let current = {
            let mut guard = self.inner.lock().expect("AeronCore mutex poisoned");
            Self::game_mode(&mut guard).policy
        };
        let next = if current == GameModePolicy::ForcedOn {
            GameModePolicy::Automatic
        } else {
            GameModePolicy::ForcedOn
        };
        self.set_game_mode(next)
    }

    pub(super) fn game_mode(guard: &mut InnerState) -> GameModeState {
        if let Some((at, state)) = &guard.cached_game_mode {
            if at.elapsed() < GAME_MODE_CACHE_TTL {
                return state.clone();
            }
        }
        let state = guard.backend.read_game_mode();
        guard.cached_game_mode = Some((Instant::now(), state.clone()));
        state
    }
}
