//! Reads whether a network interface has a link (a cable plugged in), the way `ifconfig` reports
//! `status: active`.

/// `Some(true)` when the interface reports an active link, `Some(false)` when it reports none,
/// and `None` when the state can't be read.
#[cfg(target_os = "macos")]
pub fn link_active(interface: &str) -> Option<bool> {
    // <net/if_media.h>: struct ifmediareq, read with SIOCGIFMEDIA. The SDK packs it to 4 bytes
    // (44 bytes on arm64 and x86_64), which the ioctl number encodes.
    #[repr(C, packed(4))]
    struct IfMediaReq {
        ifm_name: [libc::c_char; libc::IFNAMSIZ],
        ifm_current: libc::c_int,
        ifm_mask: libc::c_int,
        ifm_status: libc::c_int,
        ifm_active: libc::c_int,
        ifm_count: libc::c_int,
        ifm_ulist: *mut libc::c_int,
    }
    const IFM_AVALID: libc::c_int = 0x1;
    const IFM_ACTIVE: libc::c_int = 0x2;
    // _IOWR('i', 56, struct ifmediareq)
    const SIOCGIFMEDIA: libc::c_ulong = 0xC000_0000
        | (((std::mem::size_of::<IfMediaReq>() as libc::c_ulong) & 0x1FFF) << 16)
        | ((b'i' as libc::c_ulong) << 8)
        | 56;
    const _: () = assert!(std::mem::size_of::<IfMediaReq>() == 44);

    let name = interface.as_bytes();
    if name.is_empty() || name.len() >= libc::IFNAMSIZ {
        return None;
    }
    // SAFETY: a zeroed ifmediareq is valid input; the socket is closed before returning.
    unsafe {
        let mut req: IfMediaReq = std::mem::zeroed();
        for (dst, src) in req.ifm_name.iter_mut().zip(name) {
            *dst = *src as libc::c_char;
        }
        let sock = libc::socket(libc::AF_INET, libc::SOCK_DGRAM, 0);
        if sock < 0 {
            return None;
        }
        let rc = libc::ioctl(sock, SIOCGIFMEDIA, &mut req as *mut IfMediaReq);
        libc::close(sock);
        if rc != 0 || { req.ifm_status } & IFM_AVALID == 0 {
            return None;
        }
        let status = req.ifm_status;
        Some(status & IFM_ACTIVE != 0)
    }
}

#[cfg(target_os = "linux")]
pub fn link_active(interface: &str) -> Option<bool> {
    if interface.contains('/') || interface.starts_with('.') {
        return None;
    }
    // Reading `carrier` fails while the interface is down, which also means no link.
    match std::fs::read_to_string(format!("/sys/class/net/{interface}/carrier")) {
        Ok(value) => Some(value.trim() == "1"),
        Err(_) => std::path::Path::new(&format!("/sys/class/net/{interface}"))
            .exists()
            .then_some(false),
    }
}

/// On Windows the dock scan names the adapter by its device name ("Realtek USB GbE Family
/// Controller"), which IP Helper reports as the adapter's description. The connection name
/// ("Ethernet 2") is matched too.
#[cfg(windows)]
pub fn link_active(interface: &str) -> Option<bool> {
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GetAdaptersAddresses, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST,
        GAA_FLAG_SKIP_UNICAST, IP_ADAPTER_ADDRESSES_LH,
    };
    use windows_sys::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    use windows_sys::Win32::Networking::WinSock::AF_UNSPEC;

    const ERROR_SUCCESS: u32 = 0;
    const ERROR_BUFFER_OVERFLOW: u32 = 111;

    fn wide(ptr: windows_sys::core::PWSTR) -> Option<String> {
        if ptr.is_null() {
            return None;
        }
        // SAFETY: IP Helper strings are NUL-terminated and live as long as the buffer.
        unsafe {
            let len = (0..).take_while(|&i| *ptr.add(i) != 0).count();
            Some(String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len)))
        }
    }

    if interface.is_empty() {
        return None;
    }
    let flags = GAA_FLAG_SKIP_UNICAST | GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut size: u32 = 16 * 1024;
    // u64 words keep the buffer aligned for IP_ADAPTER_ADDRESSES_LH.
    let mut buffer: Vec<u64> = Vec::new();
    for _ in 0..3 {
        buffer = vec![0u64; (size as usize).div_ceil(8)];
        // SAFETY: `buffer` holds `size` bytes; the call writes the adapter list into it.
        let result = unsafe {
            GetAdaptersAddresses(
                AF_UNSPEC as u32,
                flags,
                std::ptr::null(),
                buffer.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH,
                &mut size,
            )
        };
        match result {
            ERROR_SUCCESS => break,
            ERROR_BUFFER_OVERFLOW => continue,
            _ => return None,
        }
    }
    let wanted = interface.trim();
    let mut node = buffer.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
    while !node.is_null() {
        // SAFETY: `node` points into `buffer`, which outlives this loop.
        let adapter = unsafe { &*node };
        let matches = [adapter.Description, adapter.FriendlyName]
            .into_iter()
            .filter_map(wide)
            .any(|name| name.trim().eq_ignore_ascii_case(wanted));
        if matches {
            return Some(adapter.OperStatus == IfOperStatusUp);
        }
        node = adapter.Next;
    }
    None
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
pub fn link_active(_interface: &str) -> Option<bool> {
    None
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    #[test]
    fn loopback_reads_without_media() {
        // lo0 has no media; the call must fail cleanly rather than crash.
        let _ = super::link_active("lo0");
        assert_eq!(super::link_active(""), None);
    }
}

#[cfg(all(test, target_os = "macos"))]
mod live {
    #[test]
    #[ignore]
    fn print_links() {
        for name in ["en0", "en5", "lo0", "nope9"] {
            println!("{name}: {:?}", super::link_active(name));
        }
    }
}
