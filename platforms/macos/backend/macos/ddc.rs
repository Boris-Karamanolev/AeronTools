//! DDC/CI to external displays: finding each display's IOAVService, the reader, the write queue,
//! and the bus lock that keeps their traffic apart.

use std::ffi::{c_void, CString};
use std::sync::Mutex;
use std::thread;
use std::time::Duration;

use aeron_protocols::ddc;
use tracing::debug;

use super::displays::monitor_identity;
use super::ffi::*;
use super::private_fns::IOAVServiceI2CFn;
use super::MacosBackend;
use crate::ddc_queue::{DdcWriteQueue, Spacing};
use crate::sync::lock;
use crate::DdcReader;

pub(super) struct AVServiceEntry {
    identity: ddc::MonitorIdentity,
    service: CFTypeRef,
}

unsafe impl Send for AVServiceEntry {}

impl Drop for AVServiceEntry {
    fn drop(&mut self) {
        if !self.service.is_null() {
            unsafe { CFRelease(self.service) };
        }
    }
}

pub(super) struct RetainedCF(CFTypeRef);

unsafe impl Send for RetainedCF {}

impl RetainedCF {
    pub(super) fn retain(ptr: CFTypeRef) -> Option<Self> {
        if ptr.is_null() {
            return None;
        }
        unsafe {
            CFRetain(ptr);
        }
        Some(Self(ptr))
    }
}

impl Drop for RetainedCF {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CFRelease(self.0) };
        }
    }
}

/// Serializes DDC/CI traffic to every monitor: commands that overlap get dropped or garbled.
static DDC_BUS: Mutex<()> = Mutex::new(());

/// Reads one external display over DDC/CI. Holds the bus only per command, so queued writes from
/// a slider drag can go between the fragments of a several-second capabilities read.
pub(super) struct MacDdcReader {
    service: RetainedCF,
    write: IOAVServiceI2CFn,
    read: IOAVServiceI2CFn,
}

impl MacDdcReader {
    /// MCCS asks for ~40 ms before reading a reply and ~50 ms between commands.
    const REPLY_DELAY: Duration = Duration::from_millis(40);
    const COMMAND_SPACING: Duration = Duration::from_millis(50);

    /// Sends one request and reads the reply.
    fn transact(&self, request: &[u8], reply_len: usize) -> Option<Vec<u8>> {
        let _bus = lock(&DDC_BUS);
        let mut packet = request.to_vec();
        // SAFETY: the service is retained, and both buffers outlive their call.
        let sent = unsafe {
            (self.write)(
                self.service.0,
                ddc::CHIP_ADDRESS as u32,
                ddc::DATA_ADDRESS as u32,
                packet.as_mut_ptr() as *mut c_void,
                packet.len() as u32,
            )
        } == 0;
        thread::sleep(Self::REPLY_DELAY);
        let reply = sent.then(|| {
            let mut buffer = vec![0u8; reply_len];
            let status = unsafe {
                (self.read)(
                    self.service.0,
                    ddc::CHIP_ADDRESS as u32,
                    ddc::DATA_ADDRESS as u32,
                    buffer.as_mut_ptr() as *mut c_void,
                    buffer.len() as u32,
                )
            };
            (status == 0).then_some(buffer)
        });
        thread::sleep(Self::COMMAND_SPACING);
        reply.flatten()
    }
}

impl DdcReader for MacDdcReader {
    fn read(&self, vcp: u8) -> Option<ddc::VcpValue> {
        (0..4).find_map(|_| {
            self.transact(&ddc::get_vcp_packet(vcp), 12)
                .and_then(|reply| ddc::parse_vcp_reply(&reply, vcp))
        })
    }

    fn capabilities(&self) -> Option<String> {
        let mut data: Vec<u8> = Vec::new();
        let mut offset: u16 = 0;
        while offset < 4096 {
            let fragment = (0..5).find_map(|_| {
                self.transact(&ddc::capabilities_packet(offset), 38)
                    .and_then(|reply| ddc::parse_capabilities_fragment(&reply, offset))
            });
            let Some(fragment) = fragment else {
                // A monitor that stops answering midway still gave a usable prefix.
                return (!data.is_empty()).then(|| String::from_utf8_lossy(&data).into_owned());
            };
            if fragment.is_empty() {
                break;
            }
            offset += fragment.len() as u16;
            data.extend(fragment);
        }
        data.retain(|&byte| byte != 0);
        Some(String::from_utf8_lossy(&data).into_owned())
    }
}

/// Writes wait this long after one another (MCCS inter-command spacing), or monitors drop them.
const WRITE_SPACING: Duration = Duration::from_millis(32);

/// The write queue, by display. Each write carries the display's service, retained, because the
/// backend may rediscover its services before the worker gets to it.
pub(super) type MacDdcWriteQueue = DdcWriteQueue<CGDirectDisplayID, RetainedCF>;

pub(super) fn write_queue(
    av_write: Option<IOAVServiceI2CFn>,
    av_read: Option<IOAVServiceI2CFn>,
) -> MacDdcWriteQueue {
    // A monitor that was never read (the menu-bar app sets a saved level without reading) has its
    // maximum read here, on the queue's worker.
    let read_max = move |_: &CGDirectDisplayID, service: &RetainedCF, vcp| {
        let reader = MacDdcReader {
            service: RetainedCF::retain(service.0)?,
            write: av_write?,
            read: av_read?,
        };
        reader.read(vcp).map(|value| value.max)
    };
    DdcWriteQueue::new(Spacing::AfterEveryWrite(WRITE_SPACING), read_max, move |_, service: &RetainedCF, vcp, value| {
        // Returned so the bus stays held through the spacing: a read can't follow too closely.
        let bus = lock(&DDC_BUS);
        let sent = av_write.is_some_and(|write_fn| {
            let mut pkt = ddc::set_vcp_packet(vcp, value);
            // SAFETY: the service is retained, and the packet outlives the call.
            let status = unsafe {
                write_fn(
                    service.0,
                    ddc::CHIP_ADDRESS as u32,
                    ddc::DATA_ADDRESS as u32,
                    pkt.as_mut_ptr() as *mut c_void,
                    pkt.len() as u32,
                )
            };
            if status != 0 {
                debug!("macOS DDC write failed (VCP 0x{vcp:02X}={value}): IOReturn 0x{status:08X}");
            }
            status == 0
        });
        (sent, bus)
    })
}

impl MacosBackend {
    fn discover_av_services(&self) -> Vec<AVServiceEntry> {
        let Some(create_fn) = self.fns.av_create else {
            return Vec::new();
        };
        let mut iterator: IoIteratorT = 0;
        let class_name = CString::new("DCPAVServiceProxy").unwrap();
        let ret = unsafe {
            IOServiceGetMatchingServices(
                K_IO_MAIN_PORT_DEFAULT,
                IOServiceMatching(class_name.as_ptr()),
                &mut iterator,
            )
        };
        if ret != KERN_SUCCESS {
            return Vec::new();
        }
        let mut out = Vec::new();
        loop {
            let entry = unsafe { IOIteratorNext(iterator) };
            if entry == 0 {
                break;
            }
            let location = read_cf_string_prop(entry, "Location");
            if location.as_deref() == Some("External") {
                let svc = unsafe { create_fn(std::ptr::null(), entry) };
                if !svc.is_null() {
                    let identity = read_ancestor_identity(entry).unwrap_or(ddc::MonitorIdentity {
                        vendor: 0,
                        model: 0,
                        serial: 0,
                    });
                    out.push(AVServiceEntry {
                        identity,
                        service: svc,
                    });
                }
            }
            unsafe { IOObjectRelease(entry) };
        }
        unsafe { IOObjectRelease(iterator) };
        out
    }

    pub(super) fn rediscover_av_services(&mut self) {
        self.av_services = self.discover_av_services();
        self.av_services_for = self.external_display_ids();
        self.av_services_at = Some(std::time::Instant::now());
    }

    /// The service for a write. Rediscovers when displays changed, or when the last discovery is a
    /// few seconds old: a monitor that slept or replugged keeps its display ID but gets a new
    /// service, and the write dedup must not drop a value the monitor's own buttons changed since.
    /// A slider drag stays on one discovery.
    pub(super) fn av_service_for_write(&mut self, display_id: CGDirectDisplayID) -> Option<CFTypeRef> {
        let changed = self.external_display_ids() != self.av_services_for;
        let stale = self
            .av_services_at
            .is_none_or(|at| at.elapsed() > Duration::from_secs(3));
        if changed || stale {
            self.rediscover_av_services();
            self.ddc_queue.forget_sent();
        }
        if changed {
            self.ddc_queue.ask_again();
        }
        self.av_service_for(display_id)
    }

    pub(super) fn av_service_for(&self, display_id: CGDirectDisplayID) -> Option<CFTypeRef> {
        if self.av_services.is_empty() {
            return None;
        }
        let identity = monitor_identity(display_id);
        let matches: Vec<&AVServiceEntry> = self
            .av_services
            .iter()
            .filter(|e| e.identity == identity)
            .collect();
        if matches.len() == 1 {
            return Some(matches[0].service);
        }
        if self.av_services.len() == 1 {
            return Some(self.av_services[0].service);
        }
        matches.first().map(|e| e.service)
    }

    pub(super) fn ddc_reader_for(&self, service: CFTypeRef) -> Option<MacDdcReader> {
        Some(MacDdcReader {
            service: RetainedCF::retain(service)?,
            write: self.fns.av_write?,
            read: self.fns.av_read?,
        })
    }

    pub(super) fn ddc_read(&self, service: CFTypeRef, vcp: u8) -> Option<ddc::VcpValue> {
        self.ddc_reader_for(service)?.read(vcp)
    }

    /// A 0-1 level read from the monitor. Its maximum is remembered for scaling writes.
    pub(super) fn read_level(&mut self, service: Option<CFTypeRef>, monitor_key: &str, vcp: u8) -> Option<f32> {
        let value = self.ddc_read(service?, vcp)?;
        self.displays.record_max(monitor_key, vcp, value.max);
        (value.max > 0).then(|| (f32::from(value.current) / f32::from(value.max)).clamp(0.0, 1.0))
    }
}

/// The IORegistry keys that lead from an entry to its monitor's EDID numbers.
struct IdentityKeys {
    attributes: CFStringRef,
    product: CFStringRef,
    vendor: CFStringRef,
    model: CFStringRef,
    serial: CFStringRef,
}

impl IdentityKeys {
    fn new() -> Self {
        let key = |name: &std::ffi::CStr| {
            // SAFETY: `name` is a NUL-terminated string; the default allocator is used.
            unsafe {
                CFStringCreateWithCString(std::ptr::null(), name.as_ptr(), K_CF_STRING_ENCODING_UTF8)
            }
        };
        Self {
            attributes: key(c"DisplayAttributes"),
            product: key(c"ProductAttributes"),
            vendor: key(c"LegacyManufacturerID"),
            model: key(c"ProductID"),
            serial: key(c"SerialNumber"),
        }
    }
}

impl Drop for IdentityKeys {
    fn drop(&mut self) {
        // SAFETY: each key was created in `new` and is released once.
        unsafe {
            CFRelease(self.attributes);
            CFRelease(self.product);
            CFRelease(self.vendor);
            CFRelease(self.model);
            CFRelease(self.serial);
        }
    }
}

/// The monitor an IOAVService drives, read from the nearest ancestor that describes a display.
fn read_ancestor_identity(entry: IoObjectT) -> Option<ddc::MonitorIdentity> {
    let keys = IdentityKeys::new();
    // SAFETY: `entry` is a live registry entry. Every entry the walk holds is retained once and
    // released once.
    unsafe {
        let mut current = entry;
        IOObjectRetain(current);
        let mut found = None;

        for _ in 0..12 {
            found = entry_identity(current, &keys);
            if found.is_some() {
                break;
            }
            let mut parent: IoObjectT = 0;
            if IORegistryEntryGetParentEntry(current, c"IOService".as_ptr(), &mut parent) != KERN_SUCCESS {
                break;
            }
            IOObjectRelease(current);
            current = parent;
        }

        IOObjectRelease(current);
        found
    }
}

/// The identity in this entry's own `DisplayAttributes`, if it has them.
unsafe fn entry_identity(entry: IoObjectT, keys: &IdentityKeys) -> Option<ddc::MonitorIdentity> {
    let val = IORegistryEntryCreateCFProperty(entry, keys.attributes, std::ptr::null(), 0);
    if val.is_null() {
        return None;
    }
    let mut found = None;
    if CFGetTypeID(val) == CFDictionaryGetTypeID() {
        let prod = CFDictionaryGetValue(val, keys.product);
        if !prod.is_null() && CFGetTypeID(prod) == CFDictionaryGetTypeID() {
            found = Some(ddc::MonitorIdentity {
                vendor: cf_dict_u32(prod, keys.vendor).unwrap_or(0),
                model: cf_dict_u32(prod, keys.model).unwrap_or(0),
                serial: cf_dict_u32(prod, keys.serial).unwrap_or(0),
            });
        }
    }
    CFRelease(val);
    found
}

unsafe fn cf_dict_u32(dict: CFDictionaryRef, key: CFStringRef) -> Option<u32> {
    let v = CFDictionaryGetValue(dict, key);
    if v.is_null() || CFGetTypeID(v) != CFNumberGetTypeID() {
        return None;
    }
    let mut out: i64 = 0;
    if CFNumberGetValue(v, 4, (&mut out as *mut i64) as *mut c_void) != 0 {
        Some(out as u32)
    } else {
        None
    }
}
