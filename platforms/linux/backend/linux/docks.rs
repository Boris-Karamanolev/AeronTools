//! USB dock topology from `/sys/bus/usb/devices` and `/sys/bus/thunderbolt/devices`.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use aeron_protocols::dock_topology::{self, DockLayout, DockModel, ThunderboltNode, UsbNode};

use crate::platform_shared::encode_location_id;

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

/// Linux gives every bus a synthetic root hub with the Linux Foundation's vendor id.
const LINUX_ROOT_HUB_VID: u16 = 0x1D6B;

/// One USB device as sysfs describes it, before ids and locations are worked out.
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

fn scan_sysfs_usb_nodes() -> Vec<UsbNode> {
    scan_sysfs_usb_nodes_in(Path::new("/sys/bus/usb/devices"))
}

fn scan_sysfs_usb_nodes_in(devices_dir: &Path) -> Vec<UsbNode> {
    let raw = read_sysfs_usb_devices(devices_dir);
    build_sysfs_usb_nodes(&raw)
}

/// Reads every USB device under `devices_dir`, in directory order.
fn read_sysfs_usb_devices(devices_dir: &Path) -> Vec<RawSysfsUsb> {
    let Ok(entries) = fs::read_dir(devices_dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let sys_name = entry.file_name().to_string_lossy().to_string();
            read_sysfs_usb_device(&entry.path(), sys_name)
        })
        .collect()
}

/// Reads one sysfs entry. `None` for an interface sub-directory or an entry with no ids.
fn read_sysfs_usb_device(dir: &Path, sys_name: String) -> Option<RawSysfsUsb> {
    // Skip USB interface sub-directories like `3-1.4:1.0`
    if sys_name.contains(':') {
        return None;
    }
    let vid = read_hex_u16(&dir.join("idVendor"))?;
    let pid = read_hex_u16(&dir.join("idProduct"))?;

    let canonical = fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    let (parent_name, port_chain) = parse_sysfs_usb_path(&sys_name);
    // Group sibling USB 2.0 (`usbN`) and USB 3.0 (`usbM`) buses that share the same PCI xHCI controller
    let controller_key = find_pci_controller_key(&canonical)
        .unwrap_or_else(|| sys_name.split('-').next().unwrap_or(&sys_name).to_string());

    let name = read_trimmed(&dir.join("product"))
        .unwrap_or_else(|| format!("USB Device {:04X}:{:04X}", vid, pid));
    let vendor_name = read_trimmed(&dir.join("manufacturer"));
    let device_class = read_hex_u16(&dir.join("bDeviceClass")).unwrap_or(0) as u8;
    let speed = read_trimmed(&dir.join("speed")).and_then(|sp| parse_linux_usb_speed(&sp));
    let serial_number = read_trimmed(&dir.join("serial"));
    let network_interface = find_sysfs_net_interface(dir, &sys_name);

    Some(RawSysfsUsb {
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
    })
}

/// Numbers the controllers from 1 in the order their devices were read.
fn number_controllers(raw: &[RawSysfsUsb]) -> HashMap<&str, u8> {
    let mut groups: HashMap<&str, u8> = HashMap::new();
    let mut next_group: u8 = 1;
    for item in raw {
        if !groups.contains_key(item.controller_key.as_str()) {
            groups.insert(&item.controller_key, next_group);
            next_group = next_group.saturating_add(1).max(1);
        }
    }
    groups
}

/// Whether a known dock anchor sits beneath a real hardware hub rather than directly on Linux's
/// synthetic `0x1D6B` root hub.
fn dock_anchor_is_behind_a_hub(raw: &[RawSysfsUsb], by_name_vid: &HashMap<&str, u16>) -> bool {
    raw.iter().any(|r| {
        let is_anchor = dock_topology::is_satechi_slim_hub_anchor(r.vid, r.pid)
            || dock_topology::is_razer_dock_usb_hub(r.vid, r.pid);
        if !is_anchor {
            return false;
        }
        r.parent_name
            .as_deref()
            .and_then(|pn| by_name_vid.get(pn).copied())
            .is_some_and(|pvid| pvid != LINUX_ROOT_HUB_VID)
    })
}

/// Turns the sysfs devices into nodes with ids, parents and macOS-style location ids.
fn build_sysfs_usb_nodes(raw: &[RawSysfsUsb]) -> Vec<UsbNode> {
    let controller_groups = number_controllers(raw);
    // If a dock anchor sits behind a hardware hub, drop synthetic `0x1D6B` root hubs so the dock
    // controller's USB 2.0 & USB 3.0 hubs become top-level (`parent_id: None`) roots matching
    // macOS IOKit.
    let by_name_vid: HashMap<&str, u16> = raw.iter().map(|r| (r.sys_name.as_str(), r.vid)).collect();
    let drop_linux_root_hubs = dock_anchor_is_behind_a_hub(raw, &by_name_vid);

    let id_map: HashMap<&str, u64> = raw
        .iter()
        .enumerate()
        .map(|(idx, item)| (item.sys_name.as_str(), (idx as u64) + 1))
        .collect();

    let mut out = Vec::with_capacity(raw.len());
    for item in raw {
        if drop_linux_root_hubs && item.vid == LINUX_ROOT_HUB_VID {
            continue;
        }
        let id = id_map[item.sys_name.as_str()];
        let parent_id = item.parent_name.as_deref().and_then(|pn| {
            if drop_linux_root_hubs && by_name_vid.get(pn).copied() == Some(LINUX_ROOT_HUB_VID) {
                None
            } else {
                id_map.get(pn).copied()
            }
        });
        let bus_group =
            *controller_groups.get(item.controller_key.as_str()).unwrap_or(&1) as u32;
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

/// One Thunderbolt switch as sysfs describes it, before ids are worked out.
struct RawSysfsThunderbolt {
    path: PathBuf,
    vendor_id: Option<u16>,
    model_id: Option<u16>,
    vendor_name: Option<String>,
    model_name: Option<String>,
}

fn scan_sysfs_thunderbolt_nodes() -> Vec<ThunderboltNode> {
    let Ok(entries) = fs::read_dir("/sys/bus/thunderbolt/devices") else {
        return Vec::new();
    };
    let mut raw: Vec<RawSysfsThunderbolt> = Vec::new();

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
        raw.push(RawSysfsThunderbolt {
            path: canonical,
            vendor_id,
            model_id,
            vendor_name,
            model_name,
        });
    }

    let path_to_id: HashMap<PathBuf, u64> = raw
        .iter()
        .enumerate()
        .map(|(i, item)| (item.path.clone(), (i as u64) + 1))
        .collect();

    raw.into_iter()
        .enumerate()
        .map(|(i, item)| {
            let parent_switch_id = item
                .path
                .parent()
                .and_then(|parent| path_to_id.get(parent).copied());
            ThunderboltNode {
                id: (i as u64) + 1,
                parent_switch_id,
                vendor_id: item.vendor_id,
                model_id: item.model_id,
                vendor_name: item.vendor_name,
                model_name: item.model_name,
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A throwaway sysfs tree laid out like the real one: devices nest under their controller,
    /// and `bus/usb/devices` links to each of them.
    struct SysfsFixture {
        root: PathBuf,
    }

    impl SysfsFixture {
        fn new(tag: &str) -> Self {
            let root = std::env::temp_dir().join(format!(
                "aeron-sysfs-{tag}-{}-{:?}",
                std::process::id(),
                std::thread::current().id()
            ));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(root.join("bus/usb/devices")).unwrap();
            Self { root }
        }

        fn devices_dir(&self) -> PathBuf {
            self.root.join("bus/usb/devices")
        }

        /// Adds a device at `real` (relative to the fixture root) and links it by its last name.
        fn device(&self, real: &str, files: &[(&str, &str)]) -> PathBuf {
            let dir = self.root.join(real);
            fs::create_dir_all(&dir).unwrap();
            for (file, contents) in files {
                fs::write(dir.join(file), format!("{contents}\n")).unwrap();
            }
            let link = self.devices_dir().join(dir.file_name().unwrap());
            std::os::unix::fs::symlink(&dir, link).unwrap();
            dir
        }
    }

    impl Drop for SysfsFixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn raw(sys_name: &str, controller_key: &str, vid: u16, pid: u16) -> RawSysfsUsb {
        let (parent_name, port_chain) = parse_sysfs_usb_path(sys_name);
        RawSysfsUsb {
            sys_name: sys_name.to_string(),
            parent_name,
            controller_key: controller_key.to_string(),
            port_chain,
            vid,
            pid,
            name: sys_name.to_string(),
            vendor_name: None,
            device_class: 0,
            speed: None,
            network_interface: None,
            serial_number: None,
        }
    }

    fn node(nodes: &[UsbNode], vid: u16, pid: u16) -> &UsbNode {
        nodes
            .iter()
            .find(|n| n.vendor_id == vid && n.product_id == pid)
            .expect("node is present")
    }

    #[test]
    fn splits_a_sysfs_name_into_parent_and_port_chain() {
        assert_eq!(parse_sysfs_usb_path("usb3"), (None, vec![]));
        assert_eq!(parse_sysfs_usb_path("3-1"), (Some("usb3".to_string()), vec![1]));
        assert_eq!(
            parse_sysfs_usb_path("3-1.4.2"),
            (Some("3-1.4".to_string()), vec![1, 4, 2])
        );
    }

    #[test]
    fn nodes_get_ids_parents_and_locations_from_the_read_order() {
        let devices = [
            raw("usb1", "pci-a", LINUX_ROOT_HUB_VID, 0x0002),
            raw("usb2", "pci-a", LINUX_ROOT_HUB_VID, 0x0003),
            raw("usb3", "pci-b", LINUX_ROOT_HUB_VID, 0x0002),
            raw("1-2", "pci-a", 0x046D, 0xC52B),
            raw("3-1.4", "pci-b", 0x0BDA, 0x8153),
        ];
        let nodes = build_sysfs_usb_nodes(&devices);
        assert_eq!(nodes.len(), 5);
        assert_eq!(nodes.iter().map(|n| n.id).collect::<Vec<_>>(), vec![1, 2, 3, 4, 5]);
        // Both buses of one controller share a bus byte.
        assert_eq!(nodes[0].location_id, 0x0100_0000);
        assert_eq!(nodes[1].location_id, 0x0100_0000);
        assert_eq!(nodes[2].location_id, 0x0200_0000);
        assert_eq!(nodes[3].parent_id, Some(1));
        assert_eq!(nodes[3].location_id, 0x0120_0000);
        // The parent `3-1` was never read, so this one has none.
        assert_eq!(nodes[4].parent_id, None);
        assert_eq!(nodes[4].location_id, 0x0214_0000);
    }

    #[test]
    fn root_hubs_stay_unless_a_dock_anchor_sits_behind_a_hardware_hub() {
        let model = DockModel::satechi_slim_hub_pro();
        let (vid, pid) = (model.vendor_id, model.anchor_product_id);
        assert!(dock_topology::is_satechi_slim_hub_anchor(vid, pid));

        // The anchor hangs straight off the root hub: the root hub stays.
        let direct = [
            raw("usb1", "pci-a", LINUX_ROOT_HUB_VID, 0x0002),
            raw("1-1", "pci-a", vid, pid),
        ];
        let nodes = build_sysfs_usb_nodes(&direct);
        assert_eq!(nodes.len(), 2);
        assert_eq!(node(&nodes, vid, pid).parent_id, Some(1));

        // The anchor sits behind a hardware hub: root hubs go, and their children become roots.
        let behind_hub = [
            raw("usb1", "pci-a", LINUX_ROOT_HUB_VID, 0x0002),
            raw("1-1", "pci-a", 0x8087, 0x0B40),
            raw("1-1.3", "pci-a", vid, pid),
        ];
        let nodes = build_sysfs_usb_nodes(&behind_hub);
        assert_eq!(nodes.len(), 2);
        assert!(nodes.iter().all(|n| n.vendor_id != LINUX_ROOT_HUB_VID));
        assert_eq!(node(&nodes, 0x8087, 0x0B40).parent_id, None);
        assert_eq!(node(&nodes, vid, pid).parent_id, Some(2));
        assert_eq!(node(&nodes, vid, pid).location_id, 0x0113_0000);
    }

    #[test]
    fn scans_a_sysfs_tree() {
        let fixture = SysfsFixture::new("scan");
        fixture.device(
            "devices/pci0000:00/0000:00:14.0/usb1",
            &[
                ("idVendor", "1d6b"),
                ("idProduct", "0002"),
                ("product", "xHCI Host Controller"),
                ("bDeviceClass", "09"),
                ("speed", "480"),
            ],
        );
        let adapter = fixture.device(
            "devices/pci0000:00/0000:00:14.0/usb1/1-2",
            &[
                ("idVendor", "0bda"),
                ("idProduct", "8153"),
                ("product", "USB 10/100/1000 LAN"),
                ("manufacturer", "Realtek"),
                ("bDeviceClass", "00"),
                ("speed", "5000"),
                ("serial", "001000001"),
            ],
        );
        // An interface directory with a network interface, and its link among the devices.
        fs::create_dir_all(adapter.join("1-2:1.0/net/enx00e04c680001")).unwrap();
        std::os::unix::fs::symlink(
            adapter.join("1-2:1.0"),
            fixture.devices_dir().join("1-2:1.0"),
        )
        .unwrap();
        // No ids: not a device.
        fixture.device("devices/pci0000:00/0000:00:14.0/usb1/1-5", &[("product", "Ghost")]);
        // No product name.
        fixture.device(
            "devices/pci0000:00/0000:00:14.0/usb1/1-2/1-2.4",
            &[("idVendor", "046d"), ("idProduct", "c52b")],
        );

        let nodes = scan_sysfs_usb_nodes_in(&fixture.devices_dir());
        assert_eq!(nodes.len(), 3);

        let root = node(&nodes, LINUX_ROOT_HUB_VID, 0x0002);
        assert_eq!(root.parent_id, None);
        assert_eq!(root.name, "xHCI Host Controller");
        assert_eq!(root.device_class, 0x09);
        assert_eq!(root.speed, Some(2));
        assert_eq!(root.location_id, 0x0100_0000);

        let lan = node(&nodes, 0x0BDA, 0x8153);
        assert_eq!(lan.parent_id, Some(root.id));
        assert_eq!(lan.location_id, 0x0120_0000);
        assert_eq!(lan.vendor_name.as_deref(), Some("Realtek"));
        assert_eq!(lan.speed, Some(3));
        assert_eq!(lan.serial_number.as_deref(), Some("001000001"));
        assert_eq!(lan.network_interface.as_deref(), Some("enx00e04c680001"));

        let receiver = node(&nodes, 0x046D, 0xC52B);
        assert_eq!(receiver.parent_id, Some(lan.id));
        assert_eq!(receiver.location_id, 0x0124_0000);
        assert_eq!(receiver.name, "USB Device 046D:C52B");
        assert_eq!(receiver.vendor_name, None);
        assert_eq!(receiver.network_interface, None);
    }

    #[test]
    fn a_missing_sysfs_directory_scans_to_nothing() {
        let fixture = SysfsFixture::new("missing");
        assert!(scan_sysfs_usb_nodes_in(&fixture.root.join("absent")).is_empty());
    }
}
