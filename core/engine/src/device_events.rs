//! OS notifications that replace periodic hardware polling: a device arriving or leaving (HID
//! accessories, USB and Thunderbolt docks) and a network link going up or down (dock Ethernet).
//!
//! Each platform blocks in the kernel or a system callback until something changes, so an idle
//! machine costs no wakeups here.

use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Change {
    /// A device was attached or removed.
    Devices,
    /// A network interface changed link state.
    Network,
}

pub(crate) type Listener = Arc<dyn Fn(Change) + Send + Sync>;

/// Which notifications are running. A missing source falls back to a periodic check.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Sources {
    pub devices: bool,
    pub network: bool,
}

pub(crate) fn start(listener: Listener) -> Sources {
    imp::start(listener)
}

#[cfg(target_os = "macos")]
mod imp {
    use super::{Change, Listener, Sources};
    use std::ffi::{c_char, c_void};

    type IoObject = u32;
    type KernReturn = i32;
    type NotificationPort = *mut c_void;
    type DispatchQueue = *mut c_void;
    type MatchingCallback = extern "C" fn(refcon: *mut c_void, iterator: IoObject);

    #[link(name = "IOKit", kind = "framework")]
    extern "C" {
        fn IONotificationPortCreate(main_port: u32) -> NotificationPort;
        fn IONotificationPortSetDispatchQueue(port: NotificationPort, queue: DispatchQueue);
        fn IOServiceMatching(name: *const c_char) -> *const c_void;
        fn IOServiceAddMatchingNotification(
            port: NotificationPort,
            notification_type: *const c_char,
            matching: *const c_void,
            callback: MatchingCallback,
            refcon: *mut c_void,
            iterator: *mut IoObject,
        ) -> KernReturn;
        fn IOIteratorNext(iterator: IoObject) -> IoObject;
        fn IOObjectRelease(object: IoObject) -> KernReturn;
    }

    extern "C" {
        fn dispatch_queue_create(label: *const c_char, attr: *mut c_void) -> DispatchQueue;
    }

    /// Releases every service in the iterator, which also re-arms the notification.
    fn drain(iterator: IoObject) {
        loop {
            let service = unsafe { IOIteratorNext(iterator) };
            if service == 0 {
                break;
            }
            unsafe { IOObjectRelease(service) };
        }
    }

    extern "C" fn on_match(refcon: *mut c_void, iterator: IoObject) {
        drain(iterator);
        if refcon.is_null() {
            return;
        }
        let listener = unsafe { &*(refcon as *const Listener) };
        listener(Change::Devices);
    }

    pub(super) fn start(listener: Listener) -> Sources {
        Sources {
            devices: start_iokit(listener.clone()),
            network: start_route_socket(listener),
        }
    }

    fn start_iokit(listener: Listener) -> bool {
        let port = unsafe { IONotificationPortCreate(0) };
        if port.is_null() {
            return false;
        }
        let queue = unsafe { dispatch_queue_create(c"aeron.device-events".as_ptr(), std::ptr::null_mut()) };
        if queue.is_null() {
            return false;
        }
        unsafe { IONotificationPortSetDispatchQueue(port, queue) };
        // Lives as long as the process: the port, queue and callbacks are never torn down.
        let refcon = Box::into_raw(Box::new(listener)) as *mut c_void;
        let mut armed = false;
        for class in [c"IOHIDDevice", c"IOUSBHostDevice", c"IOThunderboltSwitch"] {
            for kind in [c"IOServiceFirstMatch", c"IOServiceTerminate"] {
                let matching = unsafe { IOServiceMatching(class.as_ptr()) };
                if matching.is_null() {
                    continue;
                }
                let mut iterator: IoObject = 0;
                // Consumes `matching`.
                let result = unsafe {
                    IOServiceAddMatchingNotification(port, kind.as_ptr(), matching, on_match, refcon, &mut iterator)
                };
                if result == 0 {
                    // The devices already present arrive here; draining them arms the notification.
                    drain(iterator);
                    armed = true;
                }
            }
        }
        armed
    }

    /// The routing socket reports `RTM_IFINFO` whenever an interface's flags or link state change.
    fn start_route_socket(listener: Listener) -> bool {
        const RTM_IFINFO: u8 = 0x0e;
        let fd = unsafe { libc::socket(libc::PF_ROUTE, libc::SOCK_RAW, libc::AF_UNSPEC) };
        if fd < 0 {
            return false;
        }
        let spawned = std::thread::Builder::new()
            .name("aeron-net-events".into())
            .spawn(move || {
                let mut buf = [0u8; 2048];
                loop {
                    let n = unsafe { libc::read(fd, buf.as_mut_ptr() as *mut c_void, buf.len()) };
                    if n < 0 {
                        if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                            continue;
                        }
                        break;
                    }
                    // struct rt_msghdr: u16 length, u8 version, u8 type.
                    if n >= 4 && buf[3] == RTM_IFINFO {
                        listener(Change::Network);
                    }
                }
                unsafe { libc::close(fd) };
            });
        if spawned.is_err() {
            unsafe { libc::close(fd) };
            return false;
        }
        true
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use super::{Change, Listener, Sources};
    use std::ffi::c_void;

    const RTMGRP_LINK: u32 = 1;
    const RTM_NEWLINK: u16 = 16;
    const RTM_DELLINK: u16 = 17;

    fn netlink_socket(protocol: i32, kind: i32, groups: u32) -> Option<i32> {
        let fd = unsafe { libc::socket(libc::AF_NETLINK, kind | libc::SOCK_CLOEXEC, protocol) };
        if fd < 0 {
            return None;
        }
        let mut addr: libc::sockaddr_nl = unsafe { std::mem::zeroed() };
        addr.nl_family = libc::AF_NETLINK as libc::sa_family_t;
        addr.nl_groups = groups;
        let bound = unsafe {
            libc::bind(
                fd,
                &addr as *const libc::sockaddr_nl as *const libc::sockaddr,
                std::mem::size_of::<libc::sockaddr_nl>() as libc::socklen_t,
            )
        };
        if bound < 0 {
            unsafe { libc::close(fd) };
            return None;
        }
        Some(fd)
    }

    /// A kernel uevent is `action@devpath` followed by NUL-separated `KEY=value` pairs.
    fn uevent_is_relevant(message: &[u8]) -> bool {
        let mut fields = message.split(|byte| *byte == 0);
        let Some(header) = fields.next() else {
            return false;
        };
        if !(header.starts_with(b"add@") || header.starts_with(b"remove@")) {
            return false;
        }
        fields.any(|field| {
            matches!(
                field,
                b"SUBSYSTEM=hidraw" | b"SUBSYSTEM=usb" | b"SUBSYSTEM=thunderbolt"
            )
        })
    }

    /// True if any netlink message in the datagram is a link change.
    fn has_link_message(datagram: &[u8]) -> bool {
        let mut offset = 0;
        while offset + 16 <= datagram.len() {
            let length = u32::from_ne_bytes(datagram[offset..offset + 4].try_into().unwrap_or([0; 4])) as usize;
            let kind = u16::from_ne_bytes([datagram[offset + 4], datagram[offset + 5]]);
            if kind == RTM_NEWLINK || kind == RTM_DELLINK {
                return true;
            }
            if length < 16 {
                break;
            }
            offset += (length + 3) & !3;
        }
        false
    }

    pub(super) fn start(listener: Listener) -> Sources {
        let uevents = netlink_socket(libc::NETLINK_KOBJECT_UEVENT, libc::SOCK_DGRAM, 1);
        let links = netlink_socket(libc::NETLINK_ROUTE, libc::SOCK_RAW, RTMGRP_LINK);
        let sources = Sources {
            devices: uevents.is_some(),
            network: links.is_some(),
        };
        if uevents.is_none() && links.is_none() {
            return sources;
        }
        let spawned = std::thread::Builder::new()
            .name("aeron-device-events".into())
            .spawn(move || {
                let mut fds: Vec<libc::pollfd> = [uevents, links]
                    .into_iter()
                    .map(|fd| libc::pollfd {
                        fd: fd.unwrap_or(-1),
                        events: libc::POLLIN,
                        revents: 0,
                    })
                    .collect();
                let mut buf = vec![0u8; 16 * 1024];
                loop {
                    let ready = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, -1) };
                    if ready < 0 {
                        if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                            continue;
                        }
                        break;
                    }
                    for (slot, pollfd) in fds.iter_mut().enumerate() {
                        if pollfd.fd < 0 || pollfd.revents == 0 {
                            continue;
                        }
                        if pollfd.revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0
                            && pollfd.revents & libc::POLLIN == 0
                        {
                            pollfd.fd = -1;
                            continue;
                        }
                        let n = unsafe { libc::recv(pollfd.fd, buf.as_mut_ptr() as *mut c_void, buf.len(), 0) };
                        if n <= 0 {
                            // ENOBUFS means events were dropped: rescan rather than miss one.
                            if n < 0 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ENOBUFS) {
                                listener(if slot == 0 { Change::Devices } else { Change::Network });
                            }
                            continue;
                        }
                        let message = &buf[..n as usize];
                        if slot == 0 {
                            if uevent_is_relevant(message) {
                                listener(Change::Devices);
                            }
                        } else if has_link_message(message) {
                            listener(Change::Network);
                        }
                    }
                }
            });
        if spawned.is_err() {
            for fd in [uevents, links].into_iter().flatten() {
                unsafe { libc::close(fd) };
            }
            return Sources::default();
        }
        sources
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn picks_hid_and_usb_add_remove_only() {
            assert!(uevent_is_relevant(b"add@/devices/x/hidraw/hidraw3\0ACTION=add\0SUBSYSTEM=hidraw\0"));
            assert!(uevent_is_relevant(b"remove@/devices/x/1-2\0ACTION=remove\0SUBSYSTEM=usb\0"));
            assert!(!uevent_is_relevant(b"change@/devices/x/power_supply/BAT0\0SUBSYSTEM=power_supply\0"));
            assert!(!uevent_is_relevant(b"bind@/devices/x/1-2\0SUBSYSTEM=usb\0"));
        }
    }
}

#[cfg(windows)]
mod imp {
    use super::{Change, Listener, Sources};
    use std::ffi::c_void;
    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
        CM_Register_Notification, CM_NOTIFY_ACTION, CM_NOTIFY_ACTION_DEVICEINTERFACEARRIVAL,
        CM_NOTIFY_ACTION_DEVICEINTERFACEREMOVAL, CM_NOTIFY_EVENT_DATA, CM_NOTIFY_FILTER,
        CM_NOTIFY_FILTER_FLAG_ALL_INTERFACE_CLASSES, CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE, CR_SUCCESS,
        HCMNOTIFICATION,
    };
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        NotifyIpInterfaceChange, MIB_IPINTERFACE_ROW, MIB_NOTIFICATION_TYPE,
    };
    use windows_sys::Win32::Networking::WinSock::AF_UNSPEC;

    /// IP Helper calls this when an interface's state changes, including a cable plugged or pulled.
    unsafe extern "system" fn on_interface(
        context: *const c_void,
        _row: *const MIB_IPINTERFACE_ROW,
        _kind: MIB_NOTIFICATION_TYPE,
    ) {
        if !context.is_null() {
            let listener = unsafe { &*(context as *const Listener) };
            listener(Change::Network);
        }
    }

    unsafe extern "system" fn on_notify(
        _handle: HCMNOTIFICATION,
        context: *const c_void,
        action: CM_NOTIFY_ACTION,
        _data: *const CM_NOTIFY_EVENT_DATA,
        _size: u32,
    ) -> u32 {
        if !context.is_null()
            && (action == CM_NOTIFY_ACTION_DEVICEINTERFACEARRIVAL
                || action == CM_NOTIFY_ACTION_DEVICEINTERFACEREMOVAL)
        {
            let listener = unsafe { &*(context as *const Listener) };
            listener(Change::Devices);
        }
        0
    }

    pub(super) fn start(listener: Listener) -> Sources {
        let mut filter: CM_NOTIFY_FILTER = unsafe { std::mem::zeroed() };
        filter.cbSize = std::mem::size_of::<CM_NOTIFY_FILTER>() as u32;
        filter.Flags = CM_NOTIFY_FILTER_FLAG_ALL_INTERFACE_CLASSES;
        filter.FilterType = CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE;
        // Lives as long as the process, like the registration.
        let context = Box::into_raw(Box::new(listener)) as *const c_void;
        let mut handle: HCMNOTIFICATION = std::ptr::null_mut();
        let devices = unsafe { CM_Register_Notification(&filter, context, Some(on_notify), &mut handle) };
        let mut network_handle: HANDLE = std::ptr::null_mut();
        let network = unsafe {
            NotifyIpInterfaceChange(AF_UNSPEC, Some(on_interface), context, 0, &mut network_handle)
        };
        Sources {
            devices: devices == CR_SUCCESS,
            network: network == 0,
        }
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
mod imp {
    use super::{Listener, Sources};

    pub(super) fn start(_listener: Listener) -> Sources {
        Sources::default()
    }
}

#[cfg(all(test, target_os = "macos"))]
mod macos_tests {
    use super::*;

    #[test]
    fn registers_device_and_network_notifications() {
        let sources = start(Arc::new(|_| {}));
        assert!(sources.devices);
        assert!(sources.network);
    }
}
