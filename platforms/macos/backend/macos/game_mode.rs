//! Game Mode through Apple's `gamepolicyctl`.

use std::process::Command;

use aeron_protocols::models::GameModePolicy;
use tracing::debug;

/// Runs Apple's `gamepolicyctl` (shipped with Xcode or the Command Line Tools). Returns whether it
/// succeeded and what it printed, or None when the tool isn't installed.
pub(super) fn run_gamepolicyctl(args: &[&str]) -> Option<(bool, String)> {
    let direct = [
        "/Applications/Xcode.app/Contents/Developer/usr/bin/gamepolicyctl",
        "/Library/Developer/CommandLineTools/usr/bin/gamepolicyctl",
        "/usr/libexec/gamepolicyctl",
    ];
    let mut command = match direct.iter().find(|path| std::path::Path::new(path).exists()) {
        Some(path) => Command::new(path),
        None if std::path::Path::new("/usr/bin/xcrun").exists() => {
            let mut xcrun = Command::new("/usr/bin/xcrun");
            xcrun.arg("gamepolicyctl");
            xcrun
        }
        None => {
            debug!("gamepolicyctl not found");
            return None;
        }
    };
    let out = command.args(args).output().ok()?;
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    Some((out.status.success(), text))
}

/// Parses `gamepolicyctl game-mode status`: whether Game Mode is on, and its policy. None when the
/// output doesn't say both.
pub(super) fn parse_game_mode_status(output: &str) -> Option<(bool, GameModePolicy)> {
    let lower = strip_ansi(output).to_ascii_lowercase();
    let is_active = if lower.contains("game mode is on") {
        true
    } else if lower.contains("game mode is off") {
        false
    } else {
        return None;
    };
    let policy = if lower.contains("forced always on") {
        GameModePolicy::ForcedOn
    } else if lower.contains("forced always off") || lower.contains("currently disabled") {
        GameModePolicy::ForcedOff
    } else if lower.contains("currently automatic") {
        GameModePolicy::Automatic
    } else {
        return None;
    };
    Some((is_active, policy))
}

fn strip_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1B' && chars.peek() == Some(&'[') {
            chars.next();
            for nc in chars.by_ref() {
                if nc.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod game_mode_tests {
    use super::parse_game_mode_status;
    use aeron_protocols::models::GameModePolicy;

    #[test]
    fn parses_each_policy() {
        let auto_off = "Game mode is off.\nGame mode enablement policy is currently automatic. The system must meet all specified requirements to enable game mode.\n";
        assert_eq!(parse_game_mode_status(auto_off), Some((false, GameModePolicy::Automatic)));
        let forced_on = "Game mode is on.\nGame mode enablement policy is currently disabled. Game mode is forced always on.\n";
        assert_eq!(parse_game_mode_status(forced_on), Some((true, GameModePolicy::ForcedOn)));
        let forced_off = "Game mode is off.\nGame mode enablement policy is currently disabled. Game mode is forced always off.\n";
        assert_eq!(parse_game_mode_status(forced_off), Some((false, GameModePolicy::ForcedOff)));
    }

    #[test]
    fn strips_color_codes() {
        let on = "Game mode is \u{1B}[0;32mon\u{1B}[0;0m.\u{1B}[0;33m\u{1B}[0;0m\nGame mode enablement policy is currently disabled. Game mode is forced always on.\n";
        assert_eq!(parse_game_mode_status(on), Some((true, GameModePolicy::ForcedOn)));
        let off = "Game mode is \u{1B}[0;31moff\u{1B}[0;0m.\nGame mode enablement policy is currently automatic. The system must meet all specified requirements to enable game mode.\n";
        assert_eq!(parse_game_mode_status(off), Some((false, GameModePolicy::Automatic)));
    }

    #[test]
    fn rejects_unexpected_output() {
        assert_eq!(parse_game_mode_status("unexpected output"), None);
    }
}
