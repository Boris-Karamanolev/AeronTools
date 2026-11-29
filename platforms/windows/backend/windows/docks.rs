//! USB / Thunderbolt 4 dock port topology from the SetupAPI PnP device tree: the device records
//! and the USB nodes built from them.

use std::collections::{HashMap, HashSet};

use aeron_protocols::dock_topology::{
    self, DockLayout, DockModel, UsbNode, USB_BILLBOARD_CLASS, USB_HUB_CLASS,
};
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInfo, SetupDiGetClassDevsW,
    SetupDiGetDeviceInstanceIdW, SetupDiGetDevicePropertyW, DIGCF_ALLCLASSES, DIGCF_PRESENT,
    HDEVINFO, SP_DEVINFO_DATA,
};
use windows_sys::Win32::Devices::Properties::{
    DEVPKEY_Device_BusReportedDeviceDesc, DEVPKEY_Device_Class, DEVPKEY_Device_CompatibleIds,
    DEVPKEY_Device_DeviceDesc, DEVPKEY_Device_FriendlyName, DEVPKEY_Device_LocationInfo,
    DEVPKEY_Device_Manufacturer, DEVPKEY_Device_Parent, DEVPROPKEY, DEVPROPTYPE,
    DEVPROP_TYPE_STRING, DEVPROP_TYPE_STRING_LIST,
};
use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;

use crate::platform_shared::encode_location_id;

// MARK: - Windows PnP USB Dock Port Topology Scanner

/// One present PnP device, with the properties the dock topology needs.
#[derive(Debug, Default)]
struct WinPnpUsbRecord {
    instance_id: String,
    parent_id: Option<String>,
    friendly_name: Option<String>,
    bus_desc: Option<String>,
    manufacturer: Option<String>,
    location_info: Option<String>,
    compat_ids: Vec<String>,
    class_name: Option<String>,
}

pub(crate) fn scan_windows_usb_docks() -> (DockLayout, DockLayout) {
    let records = query_windows_pnp_usb();
    if records.is_empty() {
        return (DockLayout::empty_razer(), DockLayout::empty_satechi());
    }
    let nodes = build_windows_usb_nodes(&records);
    let razer_model = DockModel::razer_thunderbolt_4();
    let satechi_model = DockModel::satechi_slim_hub_pro();

    let razer_nodes = normalize_windows_roots(&nodes, &razer_model);
    let satechi_nodes = normalize_windows_roots(&nodes, &satechi_model);

    let razer = dock_topology::build_layout(&razer_model, &razer_nodes, &[]);
    let satechi = dock_topology::build_layout(&satechi_model, &satechi_nodes, &[]);
    (razer, satechi)
}

/// Whether a device belongs in the scan: USB devices, minus the `&MI_` interface nodes of composite
/// devices, plus every network adapter (they name the dock's Ethernet port).
fn keep_pnp_device(instance_id: &str, class_name: Option<&str>) -> bool {
    let upper = instance_id.to_ascii_uppercase();
    let is_net = class_name.is_some_and(|c| c.eq_ignore_ascii_case("Net"));
    if is_net {
        return true;
    }
    upper.starts_with("USB\\") && !upper.contains("&MI_")
}

/// Lists present devices through SetupAPI, the same set `Get-PnpDevice -PresentOnly` reports.
fn query_windows_pnp_usb() -> Vec<WinPnpUsbRecord> {
    // SAFETY: no class GUID, enumerator or window; the flags ask for every present device.
    let set = unsafe {
        SetupDiGetClassDevsW(
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null_mut(),
            DIGCF_ALLCLASSES | DIGCF_PRESENT,
        )
    };
    if set == INVALID_HANDLE_VALUE as HDEVINFO {
        return Vec::new();
    }

    let mut records = Vec::new();
    for index in 0u32.. {
        // SAFETY: SP_DEVINFO_DATA is plain data; SetupAPI only needs `cbSize` set.
        let mut info: SP_DEVINFO_DATA = unsafe { std::mem::zeroed() };
        info.cbSize = std::mem::size_of::<SP_DEVINFO_DATA>() as u32;
        // SAFETY: a valid device information set and a sized SP_DEVINFO_DATA.
        if unsafe { SetupDiEnumDeviceInfo(set, index, &mut info) } == 0 {
            break; // ERROR_NO_MORE_ITEMS
        }
        let Some(instance_id) = device_instance_id(set, &info) else {
            continue;
        };
        let class_name = device_string_property(set, &info, &DEVPKEY_Device_Class);
        if !keep_pnp_device(&instance_id, class_name.as_deref()) {
            continue;
        }
        records.push(WinPnpUsbRecord {
            parent_id: device_string_property(set, &info, &DEVPKEY_Device_Parent),
            friendly_name: device_string_property(set, &info, &DEVPKEY_Device_FriendlyName)
                .or_else(|| device_string_property(set, &info, &DEVPKEY_Device_DeviceDesc)),
            bus_desc: device_string_property(set, &info, &DEVPKEY_Device_BusReportedDeviceDesc),
            manufacturer: device_string_property(set, &info, &DEVPKEY_Device_Manufacturer),
            location_info: device_string_property(set, &info, &DEVPKEY_Device_LocationInfo),
            compat_ids: device_string_list_property(set, &info, &DEVPKEY_Device_CompatibleIds),
            class_name,
            instance_id,
        });
    }

    // SAFETY: the set came from SetupDiGetClassDevsW and is destroyed once.
    unsafe { SetupDiDestroyDeviceInfoList(set) };
    records
}

fn device_instance_id(set: HDEVINFO, info: &SP_DEVINFO_DATA) -> Option<String> {
    let mut required = 0u32;
    // SAFETY: a null buffer of size zero only asks for the required length in characters.
    unsafe { SetupDiGetDeviceInstanceIdW(set, info, std::ptr::null_mut(), 0, &mut required) };
    if required == 0 {
        return None;
    }
    let mut buffer = vec![0u16; required as usize];
    // SAFETY: the buffer holds `required` UTF-16 units.
    let ok = unsafe {
        SetupDiGetDeviceInstanceIdW(set, info, buffer.as_mut_ptr(), required, &mut required)
    };
    (ok != 0)
        .then(|| utf16_until_nul(&buffer))
        .filter(|id| !id.is_empty())
}

/// Reads a device property as UTF-16 units along with its type.
fn device_property(
    set: HDEVINFO,
    info: &SP_DEVINFO_DATA,
    key: &DEVPROPKEY,
) -> Option<(DEVPROPTYPE, Vec<u16>)> {
    let mut prop_type: DEVPROPTYPE = 0;
    let mut required = 0u32;
    // SAFETY: a null buffer of size zero only asks for the required size in bytes.
    unsafe {
        SetupDiGetDevicePropertyW(
            set,
            info,
            key,
            &mut prop_type,
            std::ptr::null_mut(),
            0,
            &mut required,
            0,
        )
    };
    if required == 0 {
        return None;
    }
    // u16 units keep the buffer aligned for the UTF-16 strings this backend reads.
    let mut buffer = vec![0u16; (required as usize).div_ceil(2)];
    // SAFETY: the buffer holds at least `required` bytes, and its byte size is passed along.
    let ok = unsafe {
        SetupDiGetDevicePropertyW(
            set,
            info,
            key,
            &mut prop_type,
            buffer.as_mut_ptr().cast(),
            (buffer.len() * 2) as u32,
            &mut required,
            0,
        )
    };
    (ok != 0).then_some((prop_type, buffer))
}

fn device_string_property(
    set: HDEVINFO,
    info: &SP_DEVINFO_DATA,
    key: &DEVPROPKEY,
) -> Option<String> {
    match device_property(set, info, key)? {
        (DEVPROP_TYPE_STRING, buffer) => Some(utf16_until_nul(&buffer)).filter(|s| !s.is_empty()),
        _ => None,
    }
}

fn device_string_list_property(
    set: HDEVINFO,
    info: &SP_DEVINFO_DATA,
    key: &DEVPROPKEY,
) -> Vec<String> {
    match device_property(set, info, key) {
        Some((DEVPROP_TYPE_STRING_LIST, buffer)) => parse_multi_sz(&buffer),
        _ => Vec::new(),
    }
}

fn utf16_until_nul(units: &[u16]) -> String {
    let end = units.iter().position(|&c| c == 0).unwrap_or(units.len());
    String::from_utf16_lossy(&units[..end])
}

/// Splits a `REG_MULTI_SZ`-style list (strings separated by NUL, ending with an empty one).
fn parse_multi_sz(units: &[u16]) -> Vec<String> {
    units
        .split(|&c| c == 0)
        .take_while(|s| !s.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

fn build_windows_usb_nodes(records: &[WinPnpUsbRecord]) -> Vec<UsbNode> {
    let net_by_usb_id = net_adapter_names_by_usb_id(records);
    let usb_records = physical_usb_records(records);
    if usb_records.is_empty() {
        return Vec::new();
    }

    // Assign stable IDs to each uppercased USB InstanceId.
    let mut id_map: HashMap<String, u64> = HashMap::new();
    let mut record_by_key: HashMap<String, &WinPnpUsbRecord> = HashMap::new();
    for (idx, rec) in usb_records.iter().enumerate() {
        let key = rec.instance_id.to_ascii_uppercase();
        id_map.entry(key.clone()).or_insert((idx as u64) + 1);
        record_by_key.insert(key, rec);
    }
    let pci_bus_map = number_host_controllers(&usb_records);

    // Build UsbNodes with nibble-encoded location_ids derived from each node's chain up to its root hub.
    let mut nodes: Vec<UsbNode> = Vec::with_capacity(usb_records.len());
    for rec in &usb_records {
        let key = rec.instance_id.to_ascii_uppercase();
        let id = id_map[&key];
        let parent_key = rec
            .parent_id
            .as_deref()
            .map(|s| s.to_ascii_uppercase())
            .filter(|k| id_map.contains_key(k));
        let parent_id = parent_key.as_ref().and_then(|k| id_map.get(k).copied());

        let (bus, port_chain) = resolve_windows_bus_and_ports(&key, &record_by_key, &pci_bus_map);
        let location_id = encode_location_id(bus.into(), &port_chain);

        let is_root = is_windows_root_hub(&key);
        let (vendor_id, product_id) = if is_root {
            (0x1D6B, 0x0003) // synthetic root hub marker (same convention as Linux)
        } else {
            parse_vid_pid(&key).unwrap_or((0, 0))
        };
        let device_class = if is_root {
            USB_HUB_CLASS
        } else {
            parse_usb_class(&rec.compat_ids, rec.friendly_name.as_deref())
        };

        nodes.push(UsbNode {
            id,
            parent_id,
            location_id,
            vendor_id,
            product_id,
            name: usb_node_name(rec, device_class),
            vendor_name: usb_vendor_name(rec),
            device_class,
            speed: None,
            network_interface: net_by_usb_id.get(&key).cloned(),
            serial_number: parse_windows_serial(&rec.instance_id),
        });
    }

    nodes
}

/// Maps a USB device InstanceId (uppercased) to the Ethernet adapter name of its `Net` class node.
/// An adapter that is a USB device itself names only itself, not the hub it hangs off. One that is
/// an interface of a composite device names that device, its parent.
fn net_adapter_names_by_usb_id(records: &[WinPnpUsbRecord]) -> HashMap<String, String> {
    let mut net_by_usb_id: HashMap<String, String> = HashMap::new();
    for rec in records {
        if rec.class_name.as_deref() == Some("Net") {
            let name = rec
                .friendly_name
                .as_deref()
                .filter(|s| !s.is_empty())
                .unwrap_or("Ethernet")
                .to_string();
            let upper_id = rec.instance_id.to_ascii_uppercase();
            if upper_id.starts_with("USB\\") && !upper_id.contains("&MI_") {
                // Single-interface USB Ethernet adapter (e.g. Realtek RTL8153 on Razer Dock)
                net_by_usb_id.insert(upper_id, name);
                continue;
            }
            if let Some(parent) = rec.parent_id.as_deref().filter(|s| !s.is_empty()) {
                let upper_parent = parent.to_ascii_uppercase();
                net_by_usb_id
                    .entry(upper_parent.clone())
                    .or_insert_with(|| name.clone());
                if let Some(base) = strip_mi_suffix(&upper_parent) {
                    net_by_usb_id.entry(base).or_insert(name);
                }
            }
        }
    }
    net_by_usb_id
}

/// The physical USB device records (composite `&MI_XX` child interfaces are left out).
fn physical_usb_records(records: &[WinPnpUsbRecord]) -> Vec<&WinPnpUsbRecord> {
    records
        .iter()
        .filter(|r| {
            let upper = r.instance_id.to_ascii_uppercase();
            upper.starts_with("USB\\") && !upper.contains("&MI_")
        })
        .collect()
}

/// Assigns a bus byte (1..=255) per PCI host controller (parent of `USB\ROOT_HUB*`).
fn number_host_controllers(usb_records: &[&WinPnpUsbRecord]) -> HashMap<String, u8> {
    let mut pci_bus_map: HashMap<String, u8> = HashMap::new();
    let mut next_bus: u8 = 1;
    for rec in usb_records {
        let key = rec.instance_id.to_ascii_uppercase();
        if is_windows_root_hub(&key) {
            pci_bus_map
                .entry(root_hub_controller_key(rec, &key))
                .or_insert_with(|| {
                    let b = next_bus;
                    next_bus = next_bus.wrapping_add(1).max(1);
                    b
                });
        }
    }
    pci_bus_map
}

/// The PCI host controller a root hub hangs off, or the hub's own key when it names no parent.
fn root_hub_controller_key(rec: &WinPnpUsbRecord, upper_instance_id: &str) -> String {
    rec.parent_id
        .as_deref()
        .map(|s| s.to_ascii_uppercase())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| upper_instance_id.to_string())
}

/// The name the device reports on the bus, else its friendly name, else a generic one.
fn usb_node_name(rec: &WinPnpUsbRecord, device_class: u8) -> String {
    rec.bus_desc
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            rec.friendly_name
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })
        .unwrap_or(if device_class == USB_HUB_CLASS {
            "USB Hub"
        } else {
            "USB Device"
        })
        .to_string()
}

/// The manufacturer, unless it's one of the placeholders Windows fills in.
fn usb_vendor_name(rec: &WinPnpUsbRecord) -> Option<String> {
    rec.manufacturer
        .as_deref()
        .map(str::trim)
        .filter(|s| {
            !s.is_empty()
                && !s.starts_with('(')
                && !s.eq_ignore_ascii_case("Microsoft")
                && !s.eq_ignore_ascii_case("Generic")
        })
        .map(ToString::to_string)
}

/// If the dock's anchor sits behind an intermediate hardware hub (depth >= 2 beneath a Windows
/// `ROOT_HUB30`), drop the synthetic root hubs so the controller's hardware USB 2.0 + USB 3.0
/// hubs become the top-level roots expected by `dock_topology::build_layout()`.
/// Conversely, if the anchor is a direct child of `ROOT_HUB30` (Goshen Ridge PCIe xHCI),
/// keep `ROOT_HUB30` as the controller hub.
fn normalize_windows_roots(nodes: &[UsbNode], model: &DockModel) -> Vec<UsbNode> {
    let Some(anchor) = nodes
        .iter()
        .find(|n| n.vendor_id == model.vendor_id && n.product_id == model.anchor_product_id)
    else {
        return nodes.to_vec();
    };

    let by_id: HashMap<u64, &UsbNode> = nodes.iter().map(|n| (n.id, n)).collect();
    let parent_is_synthetic_root = anchor
        .parent_id
        .and_then(|pid| by_id.get(&pid))
        .map(|p| p.parent_id.is_none() && p.vendor_id == 0x1D6B)
        .unwrap_or(false);

    if parent_is_synthetic_root {
        return nodes.to_vec();
    }

    let root_hub_ids: HashSet<u64> = nodes
        .iter()
        .filter(|n| n.parent_id.is_none() && n.vendor_id == 0x1D6B)
        .map(|n| n.id)
        .collect();

    if root_hub_ids.is_empty() {
        return nodes.to_vec();
    }

    nodes
        .iter()
        .filter(|n| !root_hub_ids.contains(&n.id))
        .cloned()
        .map(|mut n| {
            if let Some(pid) = n.parent_id {
                if root_hub_ids.contains(&pid) {
                    n.parent_id = None;
                }
            }
            n
        })
        .collect()
}

fn is_windows_root_hub(upper_instance_id: &str) -> bool {
    upper_instance_id.starts_with("USB\\ROOT_HUB")
}

fn resolve_windows_bus_and_ports(
    start_key: &str,
    records: &HashMap<String, &WinPnpUsbRecord>,
    pci_bus_map: &HashMap<String, u8>,
) -> (u8, Vec<u8>) {
    let mut ports_rev: Vec<u8> = Vec::new();
    let mut cur_key = start_key.to_string();
    let mut bus: u8 = 1;

    for _ in 0..10 {
        let Some(rec) = records.get(&cur_key) else {
            break;
        };
        if is_windows_root_hub(&cur_key) {
            let pci_parent = root_hub_controller_key(rec, &cur_key);
            bus = pci_bus_map.get(&pci_parent).copied().unwrap_or(1);
            break;
        }
        if let Some(port) = rec
            .location_info
            .as_deref()
            .and_then(parse_windows_port_number)
        {
            ports_rev.push(port);
        }
        match rec
            .parent_id
            .as_deref()
            .map(|s| s.to_ascii_uppercase())
            .filter(|k| records.contains_key(k))
        {
            Some(parent) => cur_key = parent,
            None => break,
        }
    }

    ports_rev.reverse();
    (bus, ports_rev)
}

/// Parses `"Port_#0004.Hub_#0002"` -> `Some(4)`.
fn parse_windows_port_number(location_info: &str) -> Option<u8> {
    let idx = location_info.find("Port_#")?;
    let rest = &location_info[idx + 6..];
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    let val = digits.parse::<u16>().ok()?;
    (val > 0 && val <= 15).then_some(val as u8)
}

/// Parses `"USB\\VID_310E&PID_0952\\..."` -> `Some((0x310E, 0x0952))`.
fn parse_vid_pid(upper_instance_id: &str) -> Option<(u16, u16)> {
    let vid_idx = upper_instance_id.find("VID_")?;
    let vid_hex = upper_instance_id.get(vid_idx + 4..vid_idx + 8)?;
    let pid_idx = upper_instance_id.find("PID_")?;
    let pid_hex = upper_instance_id.get(pid_idx + 4..pid_idx + 8)?;
    let vid = u16::from_str_radix(vid_hex, 16).ok()?;
    let pid = u16::from_str_radix(pid_hex, 16).ok()?;
    Some((vid, pid))
}

fn parse_usb_class(compat_ids: &[String], friendly_name: Option<&str>) -> u8 {
    for cid in compat_ids {
        let upper = cid.to_ascii_uppercase();
        if let Some(idx) = upper.find("CLASS_") {
            if let Some(hex) = upper.get(idx + 6..idx + 8) {
                if let Ok(cls) = u8::from_str_radix(hex, 16) {
                    if cls != 0 {
                        return cls;
                    }
                }
            }
        }
    }
    if let Some(name) = friendly_name {
        let lower = name.to_ascii_lowercase();
        if lower.contains("billboard") {
            return USB_BILLBOARD_CLASS;
        }
        if lower.contains("hub") {
            return USB_HUB_CLASS;
        }
    }
    0
}

fn parse_windows_serial(instance_id: &str) -> Option<String> {
    // Format: USB\VID_XXXX&PID_YYYY\<serial>
    // Windows synthesizes container IDs containing `&` when no hardware serial is present.
    let seg = instance_id.split('\\').nth(2)?.trim();
    if seg.is_empty() || seg.contains('&') {
        return None;
    }
    Some(seg.to_string())
}

fn strip_mi_suffix(upper_id: &str) -> Option<String> {
    let mi_idx = upper_id.find("&MI_")?;
    let slash_idx = upper_id[mi_idx..].find('\\').map(|i| i + mi_idx)?;
    Some(format!("{}{}", &upper_id[..mi_idx], &upper_id[slash_idx..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_usb_devices_and_network_adapters_like_the_old_script() {
        assert!(keep_pnp_device(
            r"USB\VID_1532&PID_0F20\000000001",
            Some("USB")
        ));
        assert!(keep_pnp_device(r"usb\root_hub30\4&1a2b3c&0&0", Some("USB")));
        assert!(keep_pnp_device(r"USB\VID_0BDA&PID_8153\001000001", None));
        // Composite interface nodes are skipped unless they are network adapters.
        assert!(!keep_pnp_device(
            r"USB\VID_046D&PID_C52B&MI_00\7&2a&0&0000",
            Some("HIDClass")
        ));
        assert!(!keep_pnp_device(
            r"USB\VID_046D&PID_C52B&mi_01\7&2a&0&0001",
            None
        ));
        assert!(keep_pnp_device(
            r"USB\VID_0BDA&PID_8156&MI_00\7&3b&0&0000",
            Some("Net")
        ));
        // Network adapters on other buses stay; everything else off USB goes.
        assert!(keep_pnp_device(
            r"PCI\VEN_8086&DEV_15F3&SUBSYS_00008086\3&11583659&0&E8",
            Some("net")
        ));
        assert!(!keep_pnp_device(
            r"PCI\VEN_8086&DEV_A0ED\3&11583659&0&A0",
            Some("USB")
        ));
        assert!(!keep_pnp_device(
            r"HID\VID_046D&PID_C52B\8&1&0&0000",
            Some("HIDClass")
        ));
    }

    #[test]
    fn splits_multi_string_properties() {
        let units: Vec<u16> = "USB\\Class_09&SubClass_00\0USB\\Class_09\0\0"
            .encode_utf16()
            .collect();
        assert_eq!(
            parse_multi_sz(&units),
            vec![
                r"USB\Class_09&SubClass_00".to_string(),
                r"USB\Class_09".to_string()
            ]
        );
        assert!(parse_multi_sz(&[0, 0]).is_empty());
        assert_eq!(
            parse_usb_class(&parse_multi_sz(&units), None),
            USB_HUB_CLASS
        );
    }

    fn record(instance_id: &str, parent_id: Option<&str>) -> WinPnpUsbRecord {
        WinPnpUsbRecord {
            instance_id: instance_id.to_string(),
            parent_id: parent_id.map(str::to_string),
            ..Default::default()
        }
    }

    #[test]
    fn builds_nodes_from_pnp_records() {
        const ROOT: &str = r"USB\ROOT_HUB30\4&1a2b3c&0&0";
        const HUB: &str = r"USB\VID_1532&PID_0F20\000000001";
        const LAN: &str = r"USB\VID_0BDA&PID_8153\001000001";
        const RECEIVER: &str = r"USB\VID_046D&PID_C52B\6&2a&0&3";
        let records = vec![
            WinPnpUsbRecord {
                friendly_name: Some("USB Root Hub (USB 3.0)".to_string()),
                manufacturer: Some("(Standard USB HUBs)".to_string()),
                ..record(ROOT, Some(r"PCI\VEN_8086&DEV_A0ED\3&11583659&0&A0"))
            },
            WinPnpUsbRecord {
                friendly_name: Some("Generic USB Hub".to_string()),
                manufacturer: Some("Razer Inc".to_string()),
                location_info: Some("Port_#0002.Hub_#0001".to_string()),
                compat_ids: vec![r"USB\Class_09&SubClass_00".to_string()],
                ..record(HUB, Some(ROOT))
            },
            WinPnpUsbRecord {
                friendly_name: Some("Realtek USB GbE Family Controller".to_string()),
                bus_desc: Some(" USB 10/100/1000 LAN ".to_string()),
                manufacturer: Some("Realtek".to_string()),
                location_info: Some("Port_#0004.Hub_#0002".to_string()),
                class_name: Some("Net".to_string()),
                ..record(LAN, Some(&HUB.to_ascii_lowercase()))
            },
            // A composite device: its interface nodes aren't devices of their own.
            WinPnpUsbRecord {
                manufacturer: Some("Microsoft".to_string()),
                location_info: Some("Port_#0003.Hub_#0002".to_string()),
                ..record(RECEIVER, Some(HUB))
            },
            record(r"USB\VID_046D&PID_C52B&MI_00\7&2a&0&0000", Some(RECEIVER)),
        ];

        let nodes = build_windows_usb_nodes(&records);
        assert_eq!(nodes.len(), 4);

        let root = &nodes[0];
        assert_eq!((root.id, root.parent_id), (1, None));
        assert_eq!((root.vendor_id, root.product_id), (0x1D6B, 0x0003));
        assert_eq!(root.device_class, USB_HUB_CLASS);
        assert_eq!(root.location_id, 0x0100_0000);
        assert_eq!(root.name, "USB Root Hub (USB 3.0)");
        assert_eq!(root.vendor_name, None);

        let hub = &nodes[1];
        assert_eq!((hub.id, hub.parent_id), (2, Some(1)));
        assert_eq!((hub.vendor_id, hub.product_id), (0x1532, 0x0F20));
        assert_eq!(hub.device_class, USB_HUB_CLASS);
        assert_eq!(hub.location_id, 0x0120_0000);
        assert_eq!(hub.name, "Generic USB Hub");
        assert_eq!(hub.vendor_name.as_deref(), Some("Razer Inc"));
        assert_eq!(hub.serial_number.as_deref(), Some("000000001"));
        // The Ethernet adapter below it doesn't name the hub.
        assert_eq!(hub.network_interface, None);

        let lan = &nodes[2];
        assert_eq!((lan.id, lan.parent_id), (3, Some(2)));
        assert_eq!(lan.location_id, 0x0124_0000);
        assert_eq!(lan.name, "USB 10/100/1000 LAN");
        assert_eq!(
            lan.network_interface.as_deref(),
            Some("Realtek USB GbE Family Controller")
        );

        let receiver = &nodes[3];
        assert_eq!((receiver.id, receiver.parent_id), (4, Some(2)));
        assert_eq!(receiver.location_id, 0x0123_0000);
        assert_eq!(receiver.name, "USB Device");
        assert_eq!(receiver.vendor_name, None);
        // Windows made up this id, so it isn't a serial number.
        assert_eq!(receiver.serial_number, None);
    }

    #[test]
    fn a_composite_adapter_names_its_usb_device() {
        let records = vec![
            record(r"USB\VID_0BDA&PID_8156\001000001", None),
            WinPnpUsbRecord {
                class_name: Some("Net".to_string()),
                ..record(
                    r"USB\VID_0BDA&PID_8156&MI_00\7&3b&0&0000",
                    Some(r"USB\VID_0BDA&PID_8156\001000001"),
                )
            },
        ];
        let names = net_adapter_names_by_usb_id(&records);
        assert_eq!(
            names.get(r"USB\VID_0BDA&PID_8156\001000001").map(String::as_str),
            Some("Ethernet")
        );
        let nodes = build_windows_usb_nodes(&records);
        assert_eq!(nodes.len(), 1);
        assert_eq!(nodes[0].network_interface.as_deref(), Some("Ethernet"));
    }

    #[test]
    fn a_single_interface_adapter_names_itself_and_not_its_hub() {
        const HUB: &str = r"USB\VID_1532&PID_0F20\000000001";
        const LAN: &str = r"USB\VID_0BDA&PID_8153\001000001";
        let records = vec![
            record(HUB, None),
            WinPnpUsbRecord {
                friendly_name: Some("Realtek USB GbE Family Controller".to_string()),
                class_name: Some("Net".to_string()),
                ..record(LAN, Some(HUB))
            },
        ];
        let names = net_adapter_names_by_usb_id(&records);
        assert_eq!(
            names,
            HashMap::from([(LAN.to_string(), "Realtek USB GbE Family Controller".to_string())])
        );
        let nodes = build_windows_usb_nodes(&records);
        assert_eq!(nodes[0].network_interface, None);
        assert_eq!(
            nodes[1].network_interface.as_deref(),
            Some("Realtek USB GbE Family Controller")
        );
    }

    #[test]
    fn each_host_controller_gets_its_own_bus() {
        let records = [
            record(r"USB\ROOT_HUB30\4&aaaa&0&0", Some(r"PCI\VEN_8086&DEV_A0ED\A")),
            record(r"USB\ROOT_HUB30\4&bbbb&0&0", Some(r"pci\ven_8086&dev_9a13\b")),
            record(r"USB\ROOT_HUB\4&cccc&0&0", None),
            record(r"USB\VID_1532&PID_0F20\000000001", Some(r"USB\ROOT_HUB30\4&bbbb&0&0")),
        ];
        let usb_records = physical_usb_records(&records);
        let buses = number_host_controllers(&usb_records);
        assert_eq!(buses.len(), 3);
        assert_eq!(buses.get(r"PCI\VEN_8086&DEV_A0ED\A"), Some(&1));
        assert_eq!(buses.get(r"PCI\VEN_8086&DEV_9A13\B"), Some(&2));
        // A root hub that names no parent stands in for its controller.
        assert_eq!(buses.get(r"USB\ROOT_HUB\4&CCCC&0&0"), Some(&3));
    }

    #[test]
    fn no_usb_devices_build_no_nodes() {
        let records = [WinPnpUsbRecord {
            class_name: Some("Net".to_string()),
            ..record(r"PCI\VEN_8086&DEV_15F3\3&11583659&0&E8", None)
        }];
        assert!(build_windows_usb_nodes(&records).is_empty());
    }
}
