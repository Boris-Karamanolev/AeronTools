//! USB dock topology from `/sys/bus/usb/devices` and `/sys/bus/thunderbolt/devices`.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use aeron_protocols::dock_topology::{self, DockLayout, DockModel, ThunderboltNode, UsbNode};

pub(crate) fn scan_sysfs_usb_docks() -> (DockLayout, DockLayout) {
    let usb_nodes = scan_sysfs_usb_nodes();
    let tb_nodes = scan_sysfs_thunderbolt_nodes();

    let razer = dock_topology::build_layout(
        &DockModel::razer_thunderbolt_4(),
        &usb_nodes,
        &tb_nodes,
    );
    let satechi = dock_topology::build_layout(
        &DockModel::satechi_slim_hub_pro(),
        &usb_nodes,
        &tb_nodes,
    );
    (razer, satechi)
}

fn scan_sysfs_usb_nodes() -> Vec<UsbNode> {
    const LINUX_ROOT_HUB_VID: u16 = 0x1D6B;

    let Ok(entries) = fs::read_dir("/sys/bus/usb/devices") else {
        return Vec::new();
    };

    struct RawSysfsUsb {
        sys_name: String,
        parent_name: Option<String>,
        controller_key: String,
        port_chain: Vec<u8>,
        vid: u16,
        pid: u16,
        name: String,
        vendor_name: Option<String>,
        device_class: u8,
        speed: Option<u8>,
        network_interface: Option<String>,
        serial_number: Option<String>,
    }

    let mut raw: Vec<RawSysfsUsb> = Vec::new();
    let mut controller_groups: HashMap<String, u8> = HashMap::new();
    let mut next_group: u8 = 1;

    for entry in entries.flatten() {
        let dir: PathBuf = entry.path();
        let sys_name = entry.file_name().to_string_lossy().to_string();
        // Skip USB interface sub-directories like `3-1.4:1.0`
        if sys_name.contains(':') {
            continue;
        }
        let Some(vid) = read_hex_u16(&dir.join("idVendor")) else {
            continue;
        };
        let Some(pid) = read_hex_u16(&dir.join("idProduct")) else {
            continue;
        };

        let canonical = fs::canonicalize(&dir).unwrap_or_else(|_| dir.clone());
        let (parent_name, port_chain) = parse_sysfs_usb_path(&sys_name);
        // Group sibling USB 2.0 (`usbN`) and USB 3.0 (`usbM`) buses that share the same PCI xHCI controller
        let controller_key = find_pci_controller_key(&canonical)
            .unwrap_or_else(|| sys_name.split('-').next().unwrap_or(&sys_name).to_string());
        if !controller_groups.contains_key(&controller_key) {
            controller_groups.insert(controller_key.clone(), next_group);
            next_group = next_group.saturating_add(1).max(1);
        }

        let name = read_trimmed(&dir.join("product"))
            .unwrap_or_else(|| format!("USB Device {:04X}:{:04X}", vid, pid));
        let vendor_name = read_trimmed(&dir.join("manufacturer"));
        let device_class = read_hex_u16(&dir.join("bDeviceClass")).unwrap_or(0) as u8;
        let speed = read_trimmed(&dir.join("speed")).and_then(|sp| parse_linux_usb_speed(&sp));
        let serial_number = read_trimmed(&dir.join("serial"));
        let network_interface = find_sysfs_net_interface(&dir, &sys_name);

        raw.push(RawSysfsUsb {
            sys_name,
            parent_name,
            controller_key,
            port_chain,
            vid,
            pid,
            name,
            vendor_name,
            device_class,
            speed,
            network_interface,
            serial_number,
        });
    }

    // Check if any known dock anchor sits beneath a real hardware hub rather than directly on Linux's
    // synthetic `0x1D6B` root hub. If so, drop synthetic `0x1D6B` root hubs so the dock controller's
    // USB 2.0 & USB 3.0 hubs become top-level (`parent_id: None`) roots matching macOS IOKit.
    let by_name_vid: HashMap<&str, u16> = raw.iter().map(|r| (r.sys_name.as_str(), r.vid)).collect();
    let drop_linux_root_hubs = raw.iter().any(|r| {
        let is_anchor = dock_topology::is_satechi_slim_hub_anchor(r.vid, r.pid)
            || dock_topology::is_razer_dock_usb_hub(r.vid, r.pid);
        if !is_anchor {
            return false;
        }
        r.parent_name
            .as_deref()
            .and_then(|pn| by_name_vid.get(pn).copied())
            .is_some_and(|pvid| pvid != LINUX_ROOT_HUB_VID)
    });

    let mut id_map: HashMap<String, u64> = HashMap::new();
    for (idx, item) in raw.iter().enumerate() {
        id_map.insert(item.sys_name.clone(), (idx as u64) + 1);
    }

    let mut out = Vec::with_capacity(raw.len());
    for item in &raw {
        if drop_linux_root_hubs && item.vid == LINUX_ROOT_HUB_VID {
            continue;
        }
        let id = id_map[&item.sys_name];
        let parent_id = item.parent_name.as_deref().and_then(|pn| {
            if drop_linux_root_hubs && by_name_vid.get(pn).copied() == Some(LINUX_ROOT_HUB_VID) {
                None
            } else {
                id_map.get(pn).copied()
            }
        });
        let bus_group = *controller_groups.get(&item.controller_key).unwrap_or(&1) as u32;
        let location_id = encode_location_id(bus_group, &item.port_chain);

        out.push(UsbNode {
            id,
            parent_id,
            location_id,
            vendor_id: item.vid,
            product_id: item.pid,
            name: item.name.clone(),
            vendor_name: item.vendor_name.clone(),
            device_class: item.device_class,
            speed: item.speed,
            network_interface: item.network_interface.clone(),
            serial_number: item.serial_number.clone(),
        });
    }
    out
}

fn scan_sysfs_thunderbolt_nodes() -> Vec<ThunderboltNode> {
    let Ok(entries) = fs::read_dir("/sys/bus/thunderbolt/devices") else {
        return Vec::new();
    };
    let mut raw: Vec<(String, PathBuf, Option<u16>, Option<u16>, Option<String>, Option<String>)> =
        Vec::new();

    for entry in entries.flatten() {
        let dir = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        // Skip domain/interface/retimer entries (e.g. `domain0`, `0-0:1.1`, `0-0:3.1`)
        if name.starts_with("domain") || name.contains(':') {
            continue;
        }
        let canonical = fs::canonicalize(&dir).unwrap_or(dir.clone());
        let vendor_id = read_hex_u16(&dir.join("vendor"));
        let model_id = read_hex_u16(&dir.join("device"));
        let vendor_name = read_trimmed(&dir.join("vendor_name"));
        let model_name = read_trimmed(&dir.join("device_name"));
        raw.push((name, canonical, vendor_id, model_id, vendor_name, model_name));
    }

    let path_to_id: HashMap<PathBuf, u64> = raw
        .iter()
        .enumerate()
        .map(|(i, (_, path, _, _, _, _))| (path.clone(), (i as u64) + 1))
        .collect();

    raw.into_iter()
        .enumerate()
        .map(|(i, (_, path, vendor_id, model_id, vendor_name, model_name))| {
            let parent_switch_id = path
                .parent()
                .and_then(|parent| path_to_id.get(parent).copied());
            ThunderboltNode {
                id: (i as u64) + 1,
                parent_switch_id,
                vendor_id,
                model_id,
                vendor_name,
                model_name,
            }
        })
        .collect()
}

fn parse_sysfs_usb_path(sys_name: &str) -> (Option<String>, Vec<u8>) {
    if sys_name.starts_with("usb") {
        return (None, Vec::new());
    }
    let Some((bus, rest)) = sys_name.split_once('-') else {
        return (None, Vec::new());
    };
    let parts: Vec<&str> = rest.split('.').collect();
    let chain: Vec<u8> = parts
        .iter()
        .filter_map(|p| p.parse::<u8>().ok())
        .collect();
    let parent = if parts.len() <= 1 {
        Some(format!("usb{bus}"))
    } else {
        Some(format!("{bus}-{}", parts[..parts.len() - 1].join(".")))
    };
    (parent, chain)
}

fn encode_location_id(bus_group: u32, port_chain: &[u8]) -> u32 {
    let mut loc = (bus_group & 0xFF) << 24;
    for (i, &port) in port_chain.iter().take(6).enumerate() {
        let shift = 20 - (i as u32 * 4);
        loc |= ((port as u32) & 0x0F) << shift;
    }
    loc
}

fn find_pci_controller_key(canonical: &Path) -> Option<String> {
    let mut cur = canonical;
    while let Some(parent) = cur.parent() {
        if let Some(name) = cur.file_name().and_then(|s| s.to_str()) {
            if name.starts_with("usb") && name[3..].chars().all(|c| c.is_ascii_digit()) {
                return Some(parent.to_string_lossy().to_string());
            }
        }
        cur = parent;
    }
    None
}

fn parse_linux_usb_speed(speed: &str) -> Option<u8> {
    match speed.trim() {
        "1.5" => Some(0),
        "12" => Some(1),
        "480" => Some(2),
        "5000" => Some(3),
        "10000" => Some(4),
        "20000" => Some(5),
        _ => None,
    }
}

fn find_sysfs_net_interface(dev_dir: &Path, sys_name: &str) -> Option<String> {
    let prefix = format!("{sys_name}:");
    let entries = fs::read_dir(dev_dir).ok()?;
    for entry in entries.flatten() {
        let fname = entry.file_name().to_string_lossy().to_string();
        if !fname.starts_with(&prefix) {
            continue;
        }
        let net_dir = entry.path().join("net");
        if let Ok(net_entries) = fs::read_dir(&net_dir) {
            for ne in net_entries.flatten() {
                let iface = ne.file_name().to_string_lossy().to_string();
                if !iface.is_empty() {
                    return Some(iface);
                }
            }
        }
    }
    None
}

fn read_trimmed(path: &Path) -> Option<String> {
    fs::read_to_string(path)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn read_hex_u16(path: &Path) -> Option<u16> {
    let raw = fs::read_to_string(path).ok()?;
    u16::from_str_radix(raw.trim(), 16).ok()
}
