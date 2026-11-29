//! Recorded HID traffic for replay tests.
//!
//! A trace is a text file of reports, one per line, in the order they crossed the wire:
//!
//! ```text
//! # A comment, to the end of the line.
//! > 10 FF 83 B5 51 00 00        the host wrote this (output report, or a feature report it set)
//! < 11 FF 83 B5 51 02 34 B0 …   the device sent this (input report, or a feature report read back)
//! < error                       the read failed: the device went away
//! ```
//!
//! Bytes are hex. `00*12` repeats a byte, and `"MX Master"` stands for its ASCII bytes. Each
//! `>` line starts an exchange that owns the `<` lines after it. `<` lines before the first `>`
//! were already queued when the trace starts.

/// Something the device sent, as the host reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Incoming {
    Report(Vec<u8>),
    /// The read failed.
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exchange {
    /// `None` only for reports queued before the first write.
    pub request: Option<Vec<u8>>,
    pub replies: Vec<Incoming>,
    /// 1-based line of the `>` line (or of the first queued report), for failure messages.
    pub line: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Trace {
    pub exchanges: Vec<Exchange>,
}

impl Trace {
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut exchanges: Vec<Exchange> = Vec::new();
        for (index, raw) in text.lines().enumerate() {
            let line_no = index + 1;
            let line = strip_comment(raw).trim();
            if line.is_empty() {
                continue;
            }
            let (direction, rest) = line.split_at(1);
            let rest = rest.trim();
            match direction {
                ">" => exchanges.push(Exchange {
                    request: Some(parse_bytes(rest).map_err(|e| format!("line {line_no}: {e}"))?),
                    replies: Vec::new(),
                    line: line_no,
                }),
                "<" => {
                    let incoming = if rest.eq_ignore_ascii_case("error") {
                        Incoming::Error
                    } else {
                        Incoming::Report(parse_bytes(rest).map_err(|e| format!("line {line_no}: {e}"))?)
                    };
                    if exchanges.is_empty() {
                        exchanges.push(Exchange {
                            request: None,
                            replies: Vec::new(),
                            line: line_no,
                        });
                    }
                    exchanges.last_mut().expect("just pushed").replies.push(incoming);
                }
                _ => return Err(format!("line {line_no}: expected `>` or `<`, found {line:?}")),
            }
        }
        Ok(Self { exchanges })
    }

    /// The first report the device sent back after the host wrote exactly `request`.
    pub fn reply_to(&self, request: &[u8]) -> Option<&[u8]> {
        self.replies_to(request).into_iter().next()
    }

    /// Every report the device sent back after the host wrote exactly `request`, in order.
    pub fn replies_to(&self, request: &[u8]) -> Vec<&[u8]> {
        self.exchanges
            .iter()
            .filter(|exchange| exchange.request.as_deref() == Some(request))
            .flat_map(|exchange| exchange.replies.iter())
            .filter_map(|incoming| match incoming {
                Incoming::Report(bytes) => Some(bytes.as_slice()),
                Incoming::Error => None,
            })
            .collect()
    }

    /// Reports queued before the first write.
    pub fn queued(&self) -> Vec<&[u8]> {
        self.exchanges
            .iter()
            .filter(|exchange| exchange.request.is_none())
            .flat_map(|exchange| exchange.replies.iter())
            .filter_map(|incoming| match incoming {
                Incoming::Report(bytes) => Some(bytes.as_slice()),
                Incoming::Error => None,
            })
            .collect()
    }

    /// Every report the device sent, queued or in reply, in order.
    pub fn reports(&self) -> Vec<&[u8]> {
        self.exchanges
            .iter()
            .flat_map(|exchange| exchange.replies.iter())
            .filter_map(|incoming| match incoming {
                Incoming::Report(bytes) => Some(bytes.as_slice()),
                Incoming::Error => None,
            })
            .collect()
    }
}

/// Formats bytes the way traces write them, for failure messages.
pub fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn strip_comment(line: &str) -> &str {
    // A `#` inside a quoted string is data.
    let mut quoted = false;
    for (at, ch) in line.char_indices() {
        match ch {
            '"' => quoted = !quoted,
            '#' if !quoted => return &line[..at],
            _ => {}
        }
    }
    line
}

fn parse_bytes(text: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut rest = text.trim_start();
    while !rest.is_empty() {
        if let Some(after_quote) = rest.strip_prefix('"') {
            let end = after_quote
                .find('"')
                .ok_or_else(|| format!("unterminated string in {text:?}"))?;
            out.extend_from_slice(&after_quote.as_bytes()[..end]);
            rest = after_quote[end + 1..].trim_start();
            continue;
        }
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let token = &rest[..end];
        rest = rest[end..].trim_start();
        let (byte, count) = match token.split_once('*') {
            Some((byte, count)) => (
                byte,
                count
                    .parse::<usize>()
                    .map_err(|_| format!("bad repeat count in {token:?}"))?,
            ),
            None => (token, 1),
        };
        if byte.len() != 2 {
            return Err(format!("expected a two-digit hex byte, found {token:?}"));
        }
        let value = u8::from_str_radix(byte, 16).map_err(|_| format!("bad hex byte {token:?}"))?;
        out.extend(std::iter::repeat_n(value, count));
    }
    if out.is_empty() {
        return Err("empty report".into());
    }
    Ok(out)
}

/// The traces in `core/protocols/fixtures`, by file name without `.trace`.
const FIXTURES: &[(&str, &str)] = &[
    ("g502_x_lightspeed_scan", include_str!("../fixtures/g502_x_lightspeed_scan.trace")),
    ("g502_x_onboard_profile_save", include_str!("../fixtures/g502_x_onboard_profile_save.trace")),
    ("bolt_link_notifications", include_str!("../fixtures/bolt_link_notifications.trace")),
    ("keychron_m3_mini_buffered_reports", include_str!("../fixtures/keychron_m3_mini_buffered_reports.trace")),
    ("keychron_m3_mini_buttons_asleep", include_str!("../fixtures/keychron_m3_mini_buttons_asleep.trace")),
    ("keychron_m3_mini_receiver_scan", include_str!("../fixtures/keychron_m3_mini_receiver_scan.trace")),
    ("mx_master_3s_bolt_scan", include_str!("../fixtures/mx_master_3s_bolt_scan.trace")),
    ("mx_master_3s_session_start", include_str!("../fixtures/mx_master_3s_session_start.trace")),
    ("mx_mechanical_backlight_config", include_str!("../fixtures/mx_mechanical_backlight_config.trace")),
    ("mx_mechanical_backlight_effect", include_str!("../fixtures/mx_mechanical_backlight_effect.trace")),
    ("razer_dock_probe", include_str!("../fixtures/razer_dock_probe.trace")),
];

/// A trace from `core/protocols/fixtures`. Panics if there is no such file or it doesn't parse.
pub fn fixture(name: &str) -> Trace {
    let (_, text) = FIXTURES
        .iter()
        .find(|(known, _)| *known == name)
        .unwrap_or_else(|| panic!("no fixture named {name:?}"));
    Trace::parse(text).unwrap_or_else(|err| panic!("{name}.trace: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_directions_repeats_strings_and_comments() {
        let trace = Trace::parse(
            "< 11 01 0B 00 00 01 00*14   # queued wheel event\n\
             \n\
             # request\n\
             > 11 01 00 0A 00 05 00*14\n\
             < 11 01 00 0A 03 00 00*14\n\
             > 11 01 03 1A 00*16\n\
             < 11 01 03 1A \"MX # 3S\" 00*9\n\
             < error\n",
        )
        .unwrap();
        assert_eq!(trace.exchanges.len(), 3);
        assert_eq!(trace.exchanges[0].request, None);
        assert_eq!(trace.queued().len(), 1);
        assert_eq!(trace.queued()[0].len(), 20);

        let request = trace.exchanges[1].request.clone().unwrap();
        assert_eq!(request.len(), 20);
        assert_eq!(trace.reply_to(&request).unwrap()[4], 0x03);

        let name = trace.exchanges[2].replies[0].clone();
        let Incoming::Report(name) = name else { panic!() };
        assert_eq!(&name[4..11], b"MX # 3S");
        assert_eq!(name.len(), 20);
        assert_eq!(trace.exchanges[2].replies[1], Incoming::Error);
        assert_eq!(trace.reports().len(), 3);
    }

    #[test]
    fn every_fixture_parses_and_is_listed() {
        for (name, _) in FIXTURES {
            assert!(!fixture(name).exchanges.is_empty(), "{name}");
        }
        let on_disk = std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures"))
            .unwrap()
            .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
            .filter(|file| file.ends_with(".trace"))
            .count();
        assert_eq!(on_disk, FIXTURES.len(), "add new fixture files to FIXTURES");
    }

    #[test]
    fn rejects_malformed_lines() {
        assert!(Trace::parse("? 11").is_err());
        assert!(Trace::parse("> 1").is_err());
        assert!(Trace::parse("> GG").is_err());
        assert!(Trace::parse("> 00*x").is_err());
        assert!(Trace::parse("< \"open").is_err());
        assert!(Trace::parse(">").is_err());
    }
}
