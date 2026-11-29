//! Dock port layout records, shared by the Razer dock and the Satechi hub, and the Satechi hub
//! state.

use aeron_protocols::dock_topology::{DockAttachedDevice, DockLayout, DockPort, DockPortKind};
use aeron_protocols::models::SatechiHubState;

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum CoreDockPortKind {
    Thunderbolt,
    UsbA,
}

impl From<DockPortKind> for CoreDockPortKind {
    fn from(v: DockPortKind) -> Self {
        match v {
            DockPortKind::Thunderbolt => Self::Thunderbolt,
            DockPortKind::UsbA => Self::UsbA,
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CoreDockAttachedDevice {
    pub id: String,
    pub name: String,
    pub detail: String,
    pub icon: String,
}

impl From<DockAttachedDevice> for CoreDockAttachedDevice {
    fn from(v: DockAttachedDevice) -> Self {
        Self {
            id: v.id,
            name: v.name,
            detail: v.detail,
            icon: v.icon,
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CoreDockPort {
    pub id: String,
    pub kind: CoreDockPortKind,
    pub number: u8,
    pub title: String,
    pub devices: Vec<CoreDockAttachedDevice>,
}

impl From<DockPort> for CoreDockPort {
    fn from(v: DockPort) -> Self {
        Self {
            id: v.id,
            kind: v.kind.into(),
            number: v.number,
            title: v.title,
            devices: v.devices.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CoreDockLayout {
    pub is_present: bool,
    pub thunderbolt: Vec<CoreDockPort>,
    pub usb_a: Vec<CoreDockPort>,
    pub ethernet_interface: Option<String>,
    pub ethernet_link_active: Option<bool>,
    pub serial_number: Option<String>,
}

impl From<DockLayout> for CoreDockLayout {
    fn from(v: DockLayout) -> Self {
        Self {
            is_present: v.is_present,
            thunderbolt: v.thunderbolt.into_iter().map(Into::into).collect(),
            usb_a: v.usb_a.into_iter().map(Into::into).collect(),
            ethernet_interface: v.ethernet_interface,
            ethernet_link_active: v.ethernet_link_active,
            serial_number: v.serial_number,
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CoreSatechiHubState {
    pub connected: bool,
    pub name: String,
    pub ports: CoreDockLayout,
}

impl From<SatechiHubState> for CoreSatechiHubState {
    fn from(v: SatechiHubState) -> Self {
        Self {
            connected: v.connected,
            name: v.name,
            ports: v.ports.into(),
        }
    }
}
