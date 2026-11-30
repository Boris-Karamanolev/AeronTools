//! Reads the monitors out of `ddcutil detect --terse`.
//!
//! The output is one block per display the tool looked at. A block starts with an unindented
//! header and its details are indented under it:
//!
//! ```text
//! Display 1
//!    I2C bus:          /dev/i2c-6
//!    DRM connector:    card1-DP-1
//!    Monitor:          DEL:DELL U2723QE:5K3QXN3
//!
//! Invalid display
//!    I2C bus:          /dev/i2c-4
//!    DRM connector:    card1-eDP-1
//!    Monitor:          BOE:0x0a1d:
//! ```
//!
//! Only `Display N` blocks answer DDC/CI. `Invalid display` (a laptop panel, usually), `Phantom
//! display` and `Busy display` blocks list a bus and a monitor too, and must not be taken for one.

/// A monitor `ddcutil` can talk to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct DetectedMonitor {
    /// The I2C bus number, as in `/dev/i2c-N`.
    pub bus: String,
    /// "Maker Model" from the EDID, when the block had one.
    pub name: Option<String>,
}

/// The block being read: whether its header was `Display N`, and what its lines gave so far.
#[derive(Default)]
struct Block {
    is_display: bool,
    bus: Option<String>,
    name: Option<String>,
}

impl Block {
    /// The monitor this block describes, if it is a working display on an I2C bus.
    fn monitor(self) -> Option<DetectedMonitor> {
        let bus = self.bus.filter(|_| self.is_display)?;
        Some(DetectedMonitor { bus, name: self.name })
    }
}

/// Whether a block header is `Display N`, the only kind that names a working display.
fn is_display_header(header: &str) -> bool {
    header
        .strip_prefix("Display ")
        .is_some_and(|number| !number.is_empty() && number.trim().chars().all(|c| c.is_ascii_digit()))
}

/// "Maker Model" from a `Monitor:` value of the form `MFG:Model:Serial`.
fn monitor_label(value: &str) -> Option<String> {
    let mut parts = value.split(':');
    let maker = parts.next().unwrap_or("").trim();
    let model = parts.next().unwrap_or("").trim();
    let label = match (maker.is_empty(), model.is_empty()) {
        (false, false) => format!("{maker} {model}"),
        (true, false) => model.to_string(),
        _ => value.trim().to_string(),
    };
    (!label.is_empty()).then_some(label)
}

/// The working displays in the output of `ddcutil detect --terse`, in the order it lists them.
pub(super) fn parse_detect_terse(text: &str) -> Vec<DetectedMonitor> {
    let mut monitors = Vec::new();
    let mut block = Block::default();

    for line in text.lines() {
        if line.trim().is_empty() {
            continue;
        }
        // Every unindented line starts a new block, whatever kind it is, so one block's bus and
        // name can never be carried into the next.
        if !line.starts_with(char::is_whitespace) {
            monitors.extend(std::mem::take(&mut block).monitor());
            block.is_display = is_display_header(line.trim_end());
            continue;
        }
        let detail = line.trim();
        if let Some(rest) = detail.strip_prefix("I2C bus:") {
            let number = rest.trim().rsplit('-').next().unwrap_or("");
            if !number.is_empty() && number.chars().all(|c| c.is_ascii_digit()) {
                block.bus = Some(number.to_string());
            }
        } else if let Some(rest) = detail.strip_prefix("Monitor:") {
            block.name = monitor_label(rest.trim());
        }
    }
    monitors.extend(block.monitor());
    monitors
}

#[cfg(test)]
mod tests {
    use super::*;

    fn monitor(bus: &str, name: &str) -> DetectedMonitor {
        DetectedMonitor { bus: bus.to_string(), name: Some(name.to_string()) }
    }

    /// A laptop with a monitor on each side of its own panel in the listing.
    const LAPTOP_WITH_TWO_MONITORS: &str = "\
Display 1
   I2C bus:          /dev/i2c-6
   DRM connector:    card1-DP-1
   Monitor:          DEL:DELL U2723QE:5K3QXN3

Invalid display
   I2C bus:          /dev/i2c-4
   DRM connector:    card1-eDP-1
   Monitor:          BOE:0x0a1d:

Display 2
   I2C bus:          /dev/i2c-7
   DRM connector:    card1-HDMI-A-1
   Monitor:          GSM:LG HDR 4K:
";

    #[test]
    fn an_invalid_display_does_not_replace_the_monitor_before_it() {
        assert_eq!(
            parse_detect_terse(LAPTOP_WITH_TWO_MONITORS),
            vec![monitor("6", "DEL DELL U2723QE"), monitor("7", "GSM LG HDR 4K")]
        );
    }

    #[test]
    fn an_invalid_display_listed_last_is_not_a_monitor() {
        let text = "\
Display 1
   I2C bus:          /dev/i2c-6
   Monitor:          DEL:DELL U2723QE:5K3QXN3

Invalid display
   I2C bus:          /dev/i2c-4
   Monitor:          BOE:0x0a1d:
";
        assert_eq!(parse_detect_terse(text), vec![monitor("6", "DEL DELL U2723QE")]);
    }

    #[test]
    fn an_invalid_display_listed_first_does_not_lend_its_bus_or_name() {
        let text = "\
Invalid display
   I2C bus:          /dev/i2c-4
   Monitor:          BOE:0x0a1d:

Display 1
   I2C bus:          /dev/i2c-6
";
        assert_eq!(
            parse_detect_terse(text),
            vec![DetectedMonitor { bus: "6".to_string(), name: None }]
        );
    }

    #[test]
    fn phantom_and_busy_displays_are_not_monitors() {
        let text = "\
Phantom display
   I2C bus:          /dev/i2c-9
   Monitor:          DEL:DELL U2723QE:5K3QXN3

Busy display
   I2C bus:          /dev/i2c-10
   Monitor:          GSM:LG HDR 4K:
";
        assert_eq!(parse_detect_terse(text), Vec::new());
    }

    #[test]
    fn a_display_with_no_i2c_bus_is_left_out() {
        // A monitor ddcutil reaches over USB has no bus this backend could write to.
        let text = "\
Display 1
   USB bus:          1.5
   Monitor:          APP:Apple Cinema HD:
";
        assert_eq!(parse_detect_terse(text), Vec::new());
    }

    #[test]
    fn a_monitor_with_no_maker_is_named_by_its_model() {
        assert_eq!(monitor_label(":LG HDR 4K:"), Some("LG HDR 4K".to_string()));
        assert_eq!(monitor_label("GSM"), Some("GSM".to_string()));
        assert_eq!(monitor_label(""), None);
    }

    #[test]
    fn no_output_is_no_monitors() {
        assert_eq!(parse_detect_terse(""), Vec::new());
        assert_eq!(parse_detect_terse("No displays found\n"), Vec::new());
    }
}
