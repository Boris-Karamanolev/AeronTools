//! CoreGraphics, IOKit, CoreFoundation and libc bindings the macOS backend calls, and the
//! IORegistry string reader its files share.

use std::ffi::{c_char, c_int, c_void, CStr, CString};

// MARK: - CoreGraphics / IOKit / CoreFoundation FFI

pub(super) type CGDirectDisplayID = u32;
pub(super) type CGDisplayConfigRef = *mut c_void;
pub(super) type CGError = i32;
pub(super) const K_CG_CONFIGURE_FOR_SESSION: u32 = 1;
pub(super) type KernReturn = i32;
pub(super) type IOReturn = i32;
pub(super) type IoObjectT = u32;
pub(super) type IoServiceT = u32;
pub(super) type IoConnectT = u32;
pub(super) type IoIteratorT = u32;
pub(super) type CFTypeRef = *const c_void;
pub(super) type CFAllocatorRef = *const c_void;
pub(super) type CFDictionaryRef = *const c_void;
pub(super) type CFDataRef = *const c_void;
pub(super) type CFArrayRef = *const c_void;
pub(super) type CFStringRef = *const c_void;

pub(super) const KERN_SUCCESS: KernReturn = 0;
pub(super) const K_IO_MAIN_PORT_DEFAULT: u32 = 0;
pub(super) const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
/// `kCFPropertyListBinaryFormat_v1_0`.
pub(super) const K_CF_PROPERTY_LIST_BINARY_FORMAT_V1_0: isize = 200;

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    pub(super) fn CGGetOnlineDisplayList(
        max_displays: u32,
        online_displays: *mut CGDirectDisplayID,
        display_count: *mut u32,
    ) -> CGError;
    pub(super) fn CGDisplayIsOnline(display: CGDirectDisplayID) -> u32;
    pub(super) fn CGDisplayIsActive(display: CGDirectDisplayID) -> i32;
    pub(super) fn CGDisplayIsBuiltin(display: CGDirectDisplayID) -> u32;
    pub(super) fn CGDisplayVendorNumber(display: CGDirectDisplayID) -> u32;
    pub(super) fn CGDisplayModelNumber(display: CGDirectDisplayID) -> u32;
    pub(super) fn CGDisplaySerialNumber(display: CGDirectDisplayID) -> u32;
    pub(super) fn CGBeginDisplayConfiguration(config: *mut CGDisplayConfigRef) -> CGError;
    pub(super) fn CGCompleteDisplayConfiguration(config: CGDisplayConfigRef, option: u32) -> CGError;
    pub(super) fn CGCancelDisplayConfiguration(config: CGDisplayConfigRef) -> CGError;
}

#[link(name = "IOKit", kind = "framework")]
extern "C" {
    pub(super) fn IOServiceMatching(name: *const c_char) -> CFDictionaryRef;
    pub(super) fn IOServiceGetMatchingService(main_port: u32, matching: CFDictionaryRef) -> IoServiceT;
    pub(super) fn IOServiceGetMatchingServices(
        main_port: u32,
        matching: CFDictionaryRef,
        existing: *mut IoIteratorT,
    ) -> KernReturn;
    pub(super) fn IOIteratorNext(iterator: IoIteratorT) -> IoObjectT;
    pub(super) fn IOServiceOpen(
        service: IoServiceT,
        owning_task: u32,
        r#type: u32,
        connect: *mut IoConnectT,
    ) -> KernReturn;
    pub(super) fn IOServiceClose(connect: IoConnectT) -> KernReturn;
    pub(super) fn IOObjectRelease(object: IoObjectT) -> KernReturn;
    pub(super) fn IOObjectRetain(object: IoObjectT) -> KernReturn;
    pub(super) fn IOObjectConformsTo(object: IoObjectT, class_name: *const c_char) -> u32;
    pub(super) fn IORegistryEntryGetRegistryEntryID(entry: IoObjectT, entry_id: *mut u64) -> KernReturn;
    pub(super) fn IORegistryEntryCreateCFProperty(
        entry: IoObjectT,
        key: CFStringRef,
        allocator: CFAllocatorRef,
        options: u32,
    ) -> CFTypeRef;
    /// Copies every property of a registry entry into a new dictionary the caller releases.
    pub(super) fn IORegistryEntryCreateCFProperties(
        entry: IoObjectT,
        properties: *mut CFDictionaryRef,
        allocator: CFAllocatorRef,
        options: u32,
    ) -> KernReturn;
    pub(super) fn IORegistryEntryGetParentEntry(
        entry: IoObjectT,
        plane: *const c_char,
        parent: *mut IoObjectT,
    ) -> KernReturn;
    pub(super) fn IORegistryEntrySearchCFProperty(
        entry: IoObjectT,
        plane: *const c_char,
        key: CFStringRef,
        allocator: CFAllocatorRef,
        options: u32,
    ) -> CFTypeRef;
    pub(super) fn IOConnectCallStructMethod(
        connection: IoConnectT,
        selector: u32,
        input_struct: *const c_void,
        input_struct_cnt: usize,
        output_struct: *mut c_void,
        output_struct_cnt: *mut usize,
    ) -> KernReturn;

    // Apple Silicon HID temperature sensor APIs (used as fallback when SMC die keys are hidden)
    pub(super) fn IOHIDEventSystemClientCreate(allocator: CFAllocatorRef) -> CFTypeRef;
    pub(super) fn IOHIDEventSystemClientSetMatching(client: CFTypeRef, matching: CFDictionaryRef);
    pub(super) fn IOHIDEventSystemClientCopyServices(client: CFTypeRef) -> CFArrayRef;
    pub(super) fn IOHIDServiceClientCopyProperty(service: CFTypeRef, key: CFStringRef) -> CFTypeRef;
    pub(super) fn IOHIDServiceClientCopyEvent(
        service: CFTypeRef,
        event_type: i64,
        options: i32,
        timeout: i64,
    ) -> CFTypeRef;
    pub(super) fn IOHIDEventGetFloatValue(event: CFTypeRef, field: u32) -> f64;

    pub(super) fn IOPMAssertionCreateWithName(
        assertion_type: CFStringRef,
        level: u32,
        name: CFStringRef,
        assertion_id: *mut u32,
    ) -> KernReturn;
    pub(super) fn IOPMAssertionRelease(assertion_id: u32) -> KernReturn;
}

/// `kIOPMAssertionLevelOn`.
pub(super) const IOPM_ASSERTION_LEVEL_ON: u32 = 255;

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    pub(super) static kCFTypeDictionaryKeyCallBacks: c_void;
    pub(super) static kCFTypeDictionaryValueCallBacks: c_void;

    pub(super) fn CFStringCreateWithCString(
        alloc: CFAllocatorRef,
        c_str: *const c_char,
        encoding: u32,
    ) -> CFStringRef;
    pub(super) fn CFStringGetCString(
        the_string: CFStringRef,
        buffer: *mut c_char,
        buffer_size: isize,
        encoding: u32,
    ) -> u8;
    pub(super) fn CFRetain(cf: CFTypeRef) -> CFTypeRef;
    pub(super) fn CFRelease(cf: CFTypeRef);
    pub(super) fn CFGetTypeID(cf: CFTypeRef) -> usize;
    pub(super) fn CFStringGetTypeID() -> usize;
    pub(super) fn CFDictionaryGetTypeID() -> usize;
    pub(super) fn CFNumberGetTypeID() -> usize;
    pub(super) fn CFDictionaryCreate(
        allocator: CFAllocatorRef,
        keys: *const *const c_void,
        values: *const *const c_void,
        num_values: isize,
        key_callbacks: *const c_void,
        value_callbacks: *const c_void,
    ) -> CFDictionaryRef;
    pub(super) fn CFDictionaryGetValue(the_dict: CFDictionaryRef, key: *const c_void) -> *const c_void;
    pub(super) fn CFNumberCreate(
        allocator: CFAllocatorRef,
        the_type: isize,
        value_ptr: *const c_void,
    ) -> CFTypeRef;
    pub(super) fn CFNumberGetValue(number: CFTypeRef, the_type: isize, value_ptr: *mut c_void) -> u8;
    pub(super) fn CFArrayGetCount(the_array: CFArrayRef) -> isize;
    /// Serializes a property list. Null when it holds something a property list can't.
    pub(super) fn CFPropertyListCreateData(
        allocator: CFAllocatorRef,
        property_list: CFTypeRef,
        format: isize,
        options: usize,
        error: *mut CFTypeRef,
    ) -> CFDataRef;
    pub(super) fn CFDataGetBytePtr(data: CFDataRef) -> *const u8;
    pub(super) fn CFDataGetLength(data: CFDataRef) -> isize;
    pub(super) fn CFArrayGetValueAtIndex(the_array: CFArrayRef, idx: isize) -> *const c_void;
}

extern "C" {
    pub(super) static mach_task_self_: u32;
    pub(super) fn sysctlbyname(
        name: *const c_char,
        oldp: *mut c_void,
        oldlenp: *mut usize,
        newp: *const c_void,
        newlen: usize,
    ) -> c_int;
}

// MARK: - IORegistry strings

/// A registry entry's string property, trimmed. None when it's missing, empty or not a string.
pub(super) fn read_cf_string_prop(entry: IoObjectT, key: &str) -> Option<String> {
    let ckey = CString::new(key).ok()?;
    let cf_key = unsafe {
        CFStringCreateWithCString(std::ptr::null(), ckey.as_ptr(), K_CF_STRING_ENCODING_UTF8)
    };
    if cf_key.is_null() {
        return None;
    }
    let val = unsafe { IORegistryEntryCreateCFProperty(entry, cf_key, std::ptr::null(), 0) };
    unsafe { CFRelease(cf_key) };
    cf_to_string_and_release(val)
}

/// Copies a CFString out and releases it. Takes ownership of `val`, which may be null.
pub(super) fn cf_to_string_and_release(val: CFTypeRef) -> Option<String> {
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
            let s = unsafe { CStr::from_ptr(buf.as_ptr()) }
                .to_string_lossy()
                .trim()
                .to_string();
            (!s.is_empty()).then_some(s)
        } else {
            None
        }
    } else {
        None
    };
    unsafe { CFRelease(val) };
    result
}
