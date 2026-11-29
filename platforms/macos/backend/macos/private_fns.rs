//! Private-framework symbols (IOAVService, DisplayServices, SkyLight), loaded with `dlopen`.

use std::ffi::{c_void, CString};

use super::ffi::*;

// MARK: - Dynamic Private Framework Handles (IOAVService + DisplayServices)

pub(super) type IOAVServiceCreateFn = unsafe extern "C" fn(CFAllocatorRef, IoServiceT) -> CFTypeRef;
pub(super) type IOAVServiceI2CFn = unsafe extern "C" fn(CFTypeRef, u32, u32, *mut c_void, u32) -> IOReturn;
pub(super) type DisplayServicesGetBrightnessFn = unsafe extern "C" fn(CGDirectDisplayID, *mut f32) -> i32;
pub(super) type DisplayServicesSetBrightnessFn = unsafe extern "C" fn(CGDirectDisplayID, f32) -> i32;
pub(super) type SLSConfigureDisplayEnabledFn =
    unsafe extern "C" fn(CGDisplayConfigRef, CGDirectDisplayID, bool) -> CGError;
pub(super) type SLSGetDisplayListFn =
    unsafe extern "C" fn(u32, *mut CGDirectDisplayID, *mut u32) -> CGError;

pub(super) struct PrivateDisplayFns {
    pub(super) av_create: Option<IOAVServiceCreateFn>,
    pub(super) av_write: Option<IOAVServiceI2CFn>,
    pub(super) av_read: Option<IOAVServiceI2CFn>,
    pub(super) ds_get_brightness: Option<DisplayServicesGetBrightnessFn>,
    pub(super) ds_set_brightness: Option<DisplayServicesSetBrightnessFn>,
    pub(super) sls_configure_display_enabled: Option<SLSConfigureDisplayEnabledFn>,
    pub(super) sls_get_display_list: Option<SLSGetDisplayListFn>,
}

unsafe impl Send for PrivateDisplayFns {}

impl PrivateDisplayFns {
    pub(super) fn load() -> Self {
        unsafe fn sym(handle: *mut c_void, name: &str) -> Option<*mut c_void> {
            let cname = CString::new(name).ok()?;
            let ptr = libc::dlsym(handle, cname.as_ptr());
            (!ptr.is_null()).then_some(ptr)
        }
        unsafe {
            let cd_path =
                CString::new("/System/Library/Frameworks/CoreDisplay.framework/CoreDisplay")
                    .unwrap();
            let cd = libc::dlopen(cd_path.as_ptr(), libc::RTLD_LAZY);
            let cd_h = if cd.is_null() { libc::RTLD_DEFAULT } else { cd };

            let ds_path = CString::new(
                "/System/Library/PrivateFrameworks/DisplayServices.framework/DisplayServices",
            )
            .unwrap();
            let ds = libc::dlopen(ds_path.as_ptr(), libc::RTLD_LAZY);
            let ds_h = if ds.is_null() { libc::RTLD_DEFAULT } else { ds };

            let sl_path = CString::new(
                "/System/Library/PrivateFrameworks/SkyLight.framework/SkyLight",
            )
            .unwrap();
            let sl = libc::dlopen(sl_path.as_ptr(), libc::RTLD_LAZY);
            let sl_h = if sl.is_null() { libc::RTLD_DEFAULT } else { sl };

            let sls_cfg = sym(sl_h, "SLSConfigureDisplayEnabled")
                .or_else(|| sym(libc::RTLD_DEFAULT, "CGSConfigureDisplayEnabled"))
                .map(|p| std::mem::transmute(p));
            let sls_list = sym(sl_h, "SLSGetDisplayList")
                .or_else(|| sym(libc::RTLD_DEFAULT, "SLSGetDisplayList"))
                .map(|p| std::mem::transmute(p));

            Self {
                av_create: sym(cd_h, "IOAVServiceCreateWithService")
                    .map(|p| std::mem::transmute(p)),
                av_write: sym(cd_h, "IOAVServiceWriteI2C").map(|p| std::mem::transmute(p)),
                av_read: sym(cd_h, "IOAVServiceReadI2C").map(|p| std::mem::transmute(p)),
                ds_get_brightness: sym(ds_h, "DisplayServicesGetBrightness")
                    .map(|p| std::mem::transmute(p)),
                ds_set_brightness: sym(ds_h, "DisplayServicesSetBrightness")
                    .map(|p| std::mem::transmute(p)),
                sls_configure_display_enabled: sls_cfg,
                sls_get_display_list: sls_list,
            }
        }
    }
}
