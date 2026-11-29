//! Windows Game Mode, read from and written to the registry
//! (`HKCU\Software\Microsoft\GameBar\AutoGameModeEnabled`), under the app's policy.

use aeron_protocols::models::{GameModePolicy, GameModeState};
use windows_sys::Win32::System::Registry::{
    RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_DWORD, RRF_RT_REG_DWORD,
};

use super::{wide, WindowsBackend};

const GAME_BAR_KEY: &str = r"Software\Microsoft\GameBar";
const GAME_MODE_VALUE: &str = "AutoGameModeEnabled";

/// Reads HKCU\Software\Microsoft\GameBar\AutoGameModeEnabled without starting `reg.exe`.
fn read_game_mode_enabled() -> Option<bool> {
    let (key, value) = (wide(GAME_BAR_KEY), wide(GAME_MODE_VALUE));
    let mut data: u32 = 0;
    let mut size = std::mem::size_of::<u32>() as u32;
    // SAFETY: NUL-terminated names and a DWORD-sized buffer whose size is passed along.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&mut data as *mut u32).cast(),
            &mut size,
        )
    };
    (status == 0).then_some(data != 0)
}

pub(super) fn write_game_mode_enabled(enabled: bool) -> Result<(), String> {
    let (key, value) = (wide(GAME_BAR_KEY), wide(GAME_MODE_VALUE));
    let data: u32 = enabled.into();
    // SAFETY: NUL-terminated names and a DWORD whose size is passed along.
    let status = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            value.as_ptr(),
            REG_DWORD,
            (&data as *const u32).cast(),
            std::mem::size_of::<u32>() as u32,
        )
    };
    if status == 0 {
        Ok(())
    } else {
        Err(format!("Unable to set Game Mode (error {status})"))
    }
}

impl WindowsBackend {
    pub(super) fn game_mode_state(&self) -> GameModeState {
        // Game Mode is on unless the user turned it off; a missing value means the default.
        let reg_enabled = read_game_mode_enabled().unwrap_or(true);

        let is_active = match self.game_mode_policy {
            GameModePolicy::ForcedOn => true,
            GameModePolicy::ForcedOff => false,
            GameModePolicy::Automatic => reg_enabled,
        };

        GameModeState {
            supported: true,
            is_active,
            policy: self.game_mode_policy,
            backend_name: "Windows Game Mode".into(),
        }
    }
}
