//! DDC/CI to external displays: finding each display's IOAVService, the reader, the coalescing
//! write queue, and the bus lock that keeps their traffic apart.

use std::collections::HashMap;
use std::ffi::{c_void, CStr, CString};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

use aeron_protocols::ddc;

use super::ffi::*;
use super::private_fns::IOAVServiceI2CFn;
use super::MacosBackend;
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

struct RetainedCF(CFTypeRef);

unsafe impl Send for RetainedCF {}

impl RetainedCF {
    fn retain(ptr: CFTypeRef) -> Option<Self> {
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
        let _bus = DDC_BUS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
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

struct DdcQueueState {
    pending: HashMap<(CGDirectDisplayID, u8), (RetainedCF, u16)>,
    last_sent: HashMap<(CGDirectDisplayID, u8), u16>,
    shutdown: bool,
}

/// Non-blocking coalescing background DDC/I2C write queue (mirrors Swift `DDCController.swift`).
/// Rapid slider drags collapse into only the latest value per `(display_id, vcp)` so callers
/// return in microseconds and the monitor smoothly tracks the slider without building a lag backlog.
pub(super) struct DdcWriteQueue {
    state: Arc<(Mutex<DdcQueueState>, Condvar)>,
}

impl DdcWriteQueue {
    pub(super) fn new(av_write: Option<IOAVServiceI2CFn>) -> Self {
        let state = Arc::new((
            Mutex::new(DdcQueueState {
                pending: HashMap::new(),
                last_sent: HashMap::new(),
                shutdown: false,
            }),
            Condvar::new(),
        ));
        let worker_state = Arc::clone(&state);
        let _ = thread::Builder::new()
            .name("aeron-ddc-writer".into())
            .spawn(move || {
                let (lock, cvar) = &*worker_state;
                loop {
                    let next_job = {
                        let mut guard = match lock.lock() {
                            Ok(g) => g,
                            Err(_) => break,
                        };
                        while guard.pending.is_empty() && !guard.shutdown {
                            guard = match cvar.wait(guard) {
                                Ok(g) => g,
                                Err(_) => return,
                            };
                        }
                        if guard.shutdown {
                            break;
                        }
                        let key = *guard.pending.keys().next().unwrap();
                        let (svc, val) = guard.pending.remove(&key).unwrap();
                        guard.last_sent.insert(key, val);
                        (key, svc, val)
                    };

                    let ((_display_id, vcp), svc, val) = next_job;
                    let _bus = DDC_BUS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                    if let Some(write_fn) = av_write {
                        let mut pkt = ddc::set_vcp_packet(vcp, val);
                        unsafe {
                            let _ = write_fn(
                                svc.0,
                                ddc::CHIP_ADDRESS as u32,
                                ddc::DATA_ADDRESS as u32,
                                pkt.as_mut_ptr() as *mut c_void,
                                pkt.len() as u32,
                            );
                        }
                    }
                    // MCCS inter-command spacing so monitors don't drop rapid I2C writes.
                    // Because newer values coalesce into `pending`, we never build a backlog.
                    thread::sleep(Duration::from_millis(32));
                }
            });
        Self { state }
    }

    pub(super) fn enqueue(&self, display_id: CGDirectDisplayID, service: CFTypeRef, vcp: u8, value: u16) {
        let Some(retained) = RetainedCF::retain(service) else {
            return;
        };
        let (lock, cvar) = &*self.state;
        if let Ok(mut guard) = lock.lock() {
            let key = (display_id, vcp);
            // Skip duplicate writes when the quantized integer VCP value didn't change
            if guard.pending.get(&key).map(|(_, v)| *v) == Some(value) {
                return;
            }
            if !guard.pending.contains_key(&key) && guard.last_sent.get(&key) == Some(&value) {
                return;
            }
            guard.pending.insert(key, (retained, value));
            cvar.notify_one();
        }
    }

    pub(super) fn clear_cache(&self) {
        let (lock, _) = &*self.state;
        if let Ok(mut guard) = lock.lock() {
            guard.last_sent.clear();
        }
    }
}

impl Drop for DdcWriteQueue {
    fn drop(&mut self) {
        let (lock, cvar) = &*self.state;
        if let Ok(mut guard) = lock.lock() {
            guard.shutdown = true;
            guard.pending.clear();
            cvar.notify_all();
        }
    }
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
            self.ddc_queue.clear_cache();
        }
        self.av_service_for(display_id)
    }

    pub(super) fn av_service_for(&self, display_id: CGDirectDisplayID) -> Option<CFTypeRef> {
        if self.av_services.is_empty() {
            return None;
        }
        let identity = ddc::MonitorIdentity {
            vendor: unsafe { CGDisplayVendorNumber(display_id) },
            model: unsafe { CGDisplayModelNumber(display_id) },
            serial: unsafe { CGDisplaySerialNumber(display_id) },
        };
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
}

fn read_cf_string_prop(entry: IoObjectT, key: &str) -> Option<String> {
    let ckey = CString::new(key).ok()?;
    let cf_key = unsafe {
        CFStringCreateWithCString(std::ptr::null(), ckey.as_ptr(), K_CF_STRING_ENCODING_UTF8)
    };
    if cf_key.is_null() {
        return None;
    }
    let val = unsafe { IORegistryEntryCreateCFProperty(entry, cf_key, std::ptr::null(), 0) };
    unsafe { CFRelease(cf_key) };
    if val.is_null() {
        return None;
    }
    let result = if unsafe { CFGetTypeID(val) == CFStringGetTypeID() } {
        let mut buf = [0i8; 256];
        let ok = unsafe {
            CFStringGetCString(
                val,
                buf.as_mut_ptr(),
                buf.len() as isize,
                K_CF_STRING_ENCODING_UTF8,
            )
        };
        if ok != 0 {
            Some(
                unsafe { CStr::from_ptr(buf.as_ptr()) }
                    .to_string_lossy()
                    .into_owned(),
            )
        } else {
            None
        }
    } else {
        None
    };
    unsafe { CFRelease(val) };
    result
}

fn read_ancestor_identity(entry: IoObjectT) -> Option<ddc::MonitorIdentity> {
    let plane = CString::new("IOService").unwrap();
    let attr_key = CString::new("DisplayAttributes").unwrap();
    let prod_key = CString::new("ProductAttributes").unwrap();
    let mfg_key = CString::new("LegacyManufacturerID").unwrap();
    let model_key = CString::new("ProductID").unwrap();
    let serial_key = CString::new("SerialNumber").unwrap();

    unsafe {
        let cf_attr = CFStringCreateWithCString(
            std::ptr::null(),
            attr_key.as_ptr(),
            K_CF_STRING_ENCODING_UTF8,
        );
        let cf_prod = CFStringCreateWithCString(
            std::ptr::null(),
            prod_key.as_ptr(),
            K_CF_STRING_ENCODING_UTF8,
        );
        let cf_mfg = CFStringCreateWithCString(
            std::ptr::null(),
            mfg_key.as_ptr(),
            K_CF_STRING_ENCODING_UTF8,
        );
        let cf_model = CFStringCreateWithCString(
            std::ptr::null(),
            model_key.as_ptr(),
            K_CF_STRING_ENCODING_UTF8,
        );
        let cf_serial = CFStringCreateWithCString(
            std::ptr::null(),
            serial_key.as_ptr(),
            K_CF_STRING_ENCODING_UTF8,
        );

        let mut current = entry;
        IOObjectRetain(current);
        let mut found = None;

        for _ in 0..12 {
            let val = IORegistryEntryCreateCFProperty(current, cf_attr, std::ptr::null(), 0);
            if !val.is_null() {
                if CFGetTypeID(val) == CFDictionaryGetTypeID() {
                    let prod = CFDictionaryGetValue(val, cf_prod);
                    if !prod.is_null() && CFGetTypeID(prod) == CFDictionaryGetTypeID() {
                        let vendor = cf_dict_u32(prod, cf_mfg).unwrap_or(0);
                        let model = cf_dict_u32(prod, cf_model).unwrap_or(0);
                        let serial = cf_dict_u32(prod, cf_serial).unwrap_or(0);
                        found = Some(ddc::MonitorIdentity {
                            vendor,
                            model,
                            serial,
                        });
                    }
                }
                CFRelease(val);
                if found.is_some() {
                    break;
                }
            }
            let mut parent: IoObjectT = 0;
            if IORegistryEntryGetParentEntry(current, plane.as_ptr(), &mut parent) != KERN_SUCCESS {
                break;
            }
            IOObjectRelease(current);
            current = parent;
        }

        IOObjectRelease(current);
        CFRelease(cf_attr);
        CFRelease(cf_prod);
        CFRelease(cf_mfg);
        CFRelease(cf_model);
        CFRelease(cf_serial);
        found
    }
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
