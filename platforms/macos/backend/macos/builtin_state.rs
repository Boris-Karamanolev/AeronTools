//! The built-in panel's ID while it's turned off, and its brightness before, kept in the app's own
//! macOS preferences so a crash or quit with the screen off can still turn it back on. The keys are
//! the ones the Mac app used before the engine took this over, so saved values carry over.

use std::ffi::{c_void, CString};

use super::ffi::{
    CFGetTypeID, CFNumberCreate, CFNumberGetTypeID, CFNumberGetValue, CFRelease, CFStringCreateWithCString, CFStringRef,
    CFTypeRef, CGDirectDisplayID, K_CF_STRING_ENCODING_UTF8,
};

const PANEL_ID_KEY: &str = "disabledBuiltinPanelID";
const BRIGHTNESS_KEY: &str = "savedBuiltinBrightness";
const K_CF_NUMBER_SINT32: isize = 3;
const K_CF_NUMBER_FLOAT32: isize = 5;

extern "C" {
    static kCFPreferencesCurrentApplication: CFStringRef;
    fn CFPreferencesCopyAppValue(key: CFStringRef, application_id: CFStringRef) -> CFTypeRef;
    fn CFPreferencesSetAppValue(key: CFStringRef, value: CFTypeRef, application_id: CFStringRef);
    fn CFPreferencesAppSynchronize(application_id: CFStringRef) -> u8;
}

fn with_key<T>(key: &str, f: impl FnOnce(CFStringRef) -> T) -> Option<T> {
    let c_key = CString::new(key).ok()?;
    // SAFETY: a valid C string; the CFString is released below.
    let cf_key = unsafe { CFStringCreateWithCString(std::ptr::null(), c_key.as_ptr(), K_CF_STRING_ENCODING_UTF8) };
    if cf_key.is_null() {
        return None;
    }
    let result = f(cf_key);
    unsafe { CFRelease(cf_key) };
    Some(result)
}

fn read_number<T: Default>(key: &str, number_type: isize) -> Option<T> {
    with_key(key, |cf_key| {
        // SAFETY: copies a retained value (or null), released below.
        let value = unsafe { CFPreferencesCopyAppValue(cf_key, kCFPreferencesCurrentApplication) };
        if value.is_null() {
            return None;
        }
        let mut out = T::default();
        let ok = unsafe { CFGetTypeID(value) == CFNumberGetTypeID() }
            && unsafe { CFNumberGetValue(value, number_type, (&mut out as *mut T).cast::<c_void>()) } != 0;
        unsafe { CFRelease(value) };
        ok.then_some(out)
    })
    .flatten()
}

fn write_number<T>(key: &str, number_type: isize, value: Option<T>) {
    with_key(key, |cf_key| {
        let number = value.map(|v| unsafe { CFNumberCreate(std::ptr::null(), number_type, (&v as *const T).cast::<c_void>()) });
        let cf_value = number.unwrap_or(std::ptr::null());
        // SAFETY: a null value removes the key; the number is released after the preferences retain it.
        unsafe {
            CFPreferencesSetAppValue(cf_key, cf_value, kCFPreferencesCurrentApplication);
            CFPreferencesAppSynchronize(kCFPreferencesCurrentApplication);
            if !cf_value.is_null() {
                CFRelease(cf_value);
            }
        }
    });
}

/// The panel turned off by this app, if it's still recorded as off.
pub(super) fn load_panel_id() -> Option<CGDirectDisplayID> {
    read_number::<i32>(PANEL_ID_KEY, K_CF_NUMBER_SINT32)
        .filter(|&id| id > 0)
        .map(|id| id as CGDirectDisplayID)
}

pub(super) fn store_panel_id(panel_id: Option<CGDirectDisplayID>) {
    write_number(PANEL_ID_KEY, K_CF_NUMBER_SINT32, panel_id.map(|id| id as i32));
}

/// The built-in screen's brightness before it was last turned off.
pub(super) fn load_brightness() -> Option<f32> {
    read_number::<f32>(BRIGHTNESS_KEY, K_CF_NUMBER_FLOAT32).filter(|&level| level > 0.05)
}

pub(super) fn store_brightness(level: f32) {
    write_number(BRIGHTNESS_KEY, K_CF_NUMBER_FLOAT32, Some(level));
}

#[cfg(test)]
mod live {
    /// Writes to the test binary's own preferences domain, so it's opt-in.
    #[test]
    #[ignore]
    fn round_trips_through_preferences() {
        super::store_panel_id(Some(42));
        super::store_brightness(0.6);
        assert_eq!(super::load_panel_id(), Some(42));
        assert!((super::load_brightness().unwrap() - 0.6).abs() < 1e-6);
        super::store_panel_id(None);
        assert_eq!(super::load_panel_id(), None);
    }
}
