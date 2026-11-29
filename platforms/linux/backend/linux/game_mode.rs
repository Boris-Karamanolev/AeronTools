//! Game Mode: SteamOS gamescope or Feral `gamemoded`, under the app's policy.

use std::process::Command;

use aeron_protocols::models::{GameModePolicy, GameModeState};

use super::LinuxBackend;

impl LinuxBackend {
    /// What `read_game_mode` reports.
    pub(super) fn game_mode_state(&self) -> GameModeState {
        let gamescope_running = std::env::var("XDG_CURRENT_DESKTOP")
            .map(|v| v.to_ascii_lowercase().contains("gamescope"))
            .unwrap_or(false);

        let gamemoded_active = Command::new("gamemoded")
            .arg("-s")
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).contains("is active"))
            .unwrap_or(false);

        let is_active = match self.game_mode_policy {
            GameModePolicy::ForcedOn => true,
            GameModePolicy::ForcedOff => false,
            GameModePolicy::Automatic => gamescope_running || gamemoded_active,
        };

        GameModeState {
            supported: true,
            is_active,
            policy: self.game_mode_policy,
            backend_name: if gamescope_running {
                "SteamOS GameScope".into()
            } else {
                "Linux GameMode".into()
            },
        }
    }
}
