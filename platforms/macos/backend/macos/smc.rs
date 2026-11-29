//! The AppleSMC client and the SMC temperature sensor keys for each chip.

use std::collections::HashMap;
use std::ffi::{c_void, CStr, CString};

use super::ffi::*;

// MARK: - AppleSMC Client (exact 80-byte kernel SMCParamStruct from SMCConnection.swift)

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct SmcVersion {
    major: u8,
    minor: u8,
    build: u8,
    reserved: u8,
    release: u16,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct SmcPLimitData {
    version: u16,
    length: u16,
    cpu_p_limit: u32,
    gpu_p_limit: u32,
    mem_p_limit: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct SmcKeyInfo {
    data_size: u32,
    data_type: u32,
    data_attributes: u8,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct SmcParamStruct {
    key: u32,
    vers: SmcVersion,
    p_limit_data: SmcPLimitData,
    key_info: SmcKeyInfo,
    result: u8,
    status: u8,
    data8: u8,
    data32: u32,
    bytes: [u8; 32],
}

impl Default for SmcParamStruct {
    fn default() -> Self {
        Self {
            key: 0,
            vers: SmcVersion::default(),
            p_limit_data: SmcPLimitData::default(),
            key_info: SmcKeyInfo::default(),
            result: 0,
            status: 0,
            data8: 0,
            data32: 0,
            bytes: [0u8; 32],
        }
    }
}

pub(super) struct SmcClient {
    connection: IoConnectT,
    key_info_cache: HashMap<u32, SmcKeyInfo>,
}

impl SmcClient {
    const HANDLE_YPC_EVENT: u32 = 2;
    const CMD_READ_KEY: u8 = 5;
    const CMD_GET_KEY_INFO: u8 = 9;

    pub(super) fn open() -> Option<Self> {
        let name = CString::new("AppleSMC").ok()?;
        let service = unsafe {
            IOServiceGetMatchingService(K_IO_MAIN_PORT_DEFAULT, IOServiceMatching(name.as_ptr()))
        };
        if service == 0 {
            return None;
        }
        let mut conn: IoConnectT = 0;
        let ret = unsafe { IOServiceOpen(service, mach_task_self_, 0, &mut conn) };
        unsafe { IOObjectRelease(service) };
        if ret != KERN_SUCCESS {
            return None;
        }
        Some(Self {
            connection: conn,
            key_info_cache: HashMap::new(),
        })
    }

    fn four_char_code(s: &str) -> u32 {
        s.bytes()
            .take(4)
            .fold(0u32, |acc, b| (acc << 8) | (b as u32))
    }

    fn type_string(code: u32) -> [u8; 4] {
        code.to_be_bytes()
    }

    fn call(&self, input: SmcParamStruct) -> Option<SmcParamStruct> {
        let mut output = SmcParamStruct::default();
        let mut output_size = std::mem::size_of::<SmcParamStruct>();
        let ret = unsafe {
            IOConnectCallStructMethod(
                self.connection,
                Self::HANDLE_YPC_EVENT,
                (&input as *const SmcParamStruct) as *const c_void,
                std::mem::size_of::<SmcParamStruct>(),
                (&mut output as *mut SmcParamStruct) as *mut c_void,
                &mut output_size,
            )
        };
        if ret == KERN_SUCCESS && output.result == 0 {
            Some(output)
        } else {
            None
        }
    }

    fn key_info(&mut self, code: u32) -> Option<SmcKeyInfo> {
        if let Some(&cached) = self.key_info_cache.get(&code) {
            return Some(cached);
        }
        let mut input = SmcParamStruct::default();
        input.key = code;
        input.data8 = Self::CMD_GET_KEY_INFO;
        let out = self.call(input)?;
        self.key_info_cache.insert(code, out.key_info);
        Some(out.key_info)
    }

    pub(super) fn read_value(&mut self, key: &str) -> Option<f64> {
        let code = Self::four_char_code(key);
        let info = self.key_info(code)?;
        let mut input = SmcParamStruct::default();
        input.key = code;
        input.key_info.data_size = info.data_size;
        input.data8 = Self::CMD_READ_KEY;
        let out = self.call(input)?;
        let size = (info.data_size as usize).min(32);
        let bytes = &out.bytes[..size];
        match &Self::type_string(info.data_type) {
            b"flt " if bytes.len() >= 4 => {
                let val = f32::from_ne_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
                Some(val as f64)
            }
            b"fpe2" if bytes.len() >= 2 => {
                Some((((bytes[0] as u16) << 8) | (bytes[1] as u16)) as f64 / 4.0)
            }
            b"sp78" if bytes.len() >= 2 => {
                Some(i16::from_be_bytes([bytes[0], bytes[1]]) as f64 / 256.0)
            }
            b"ui8 " | b"ui16" | b"ui32" => {
                let v = bytes.iter().fold(0u32, |acc, &b| (acc << 8) | (b as u32));
                Some(v as f64)
            }
            _ => None,
        }
    }
}

impl Drop for SmcClient {
    fn drop(&mut self) {
        unsafe {
            IOServiceClose(self.connection);
        }
    }
}

pub(super) struct SensorKeys {
    pub(super) cpu: Vec<&'static str>,
    pub(super) gpu: Vec<&'static str>,
}

impl SensorKeys {
    pub(super) fn for_current_chip() -> Self {
        let brand = cpu_brand_string();
        if brand.contains("Intel") {
            return Self {
                cpu: vec!["TC0P", "TC0D", "TC0E", "TC0F"],
                gpu: vec!["TG0P", "TG0D", "TCGC"],
            };
        }
        if brand.contains("M1") {
            return Self {
                cpu: vec![
                    "Tp09", "Tp0T", "Tp01", "Tp05", "Tp0D", "Tp0H", "Tp0L", "Tp0P", "Tp0X", "Tp0b",
                ],
                gpu: vec!["Tg05", "Tg0D", "Tg0L", "Tg0T"],
            };
        }
        if brand.contains("M2") {
            return Self {
                cpu: vec![
                    "Tp1h", "Tp1t", "Tp1p", "Tp1l", "Tp01", "Tp05", "Tp09", "Tp0D", "Tp0X", "Tp0b",
                    "Tp0f", "Tp0j",
                ],
                gpu: vec!["Tg0f", "Tg0j"],
            };
        }
        if brand.contains("M3") {
            return Self {
                cpu: vec![
                    "Te05", "Te0L", "Te0P", "Te0S", "Tf04", "Tf09", "Tf0A", "Tf0B", "Tf0D", "Tf0E",
                    "Tf44", "Tf49", "Tf4A", "Tf4B", "Tf4D", "Tf4E",
                ],
                gpu: vec!["Tf14", "Tf18", "Tf19", "Tf1A", "Tf24", "Tf28", "Tf29", "Tf2A"],
            };
        }
        if brand.contains("M4") {
            return Self {
                cpu: vec![
                    "Te05", "Te0S", "Te09", "Te0H", "Tp01", "Tp05", "Tp09", "Tp0D", "Tp0V", "Tp0Y",
                    "Tp0b", "Tp0e",
                ],
                gpu: vec![
                    "Tg0G", "Tg0H", "Tg1U", "Tg1k", "Tg0K", "Tg0L", "Tg0d", "Tg0e", "Tg0j", "Tg0k",
                ],
            };
        }
        Self {
            cpu: vec![
                "Te05", "Te0S", "Te09", "Te0H", "Te0L", "Te0P", "Tp01", "Tp05", "Tp09", "Tp0D",
                "Tp0H", "Tp0L", "Tp0P", "Tp0T", "Tp0V", "Tp0X", "Tp0Y", "Tp0b", "Tp0e", "Tp0f",
                "Tp0j", "Tp1h", "Tp1l", "Tp1p", "Tp1t", "Tf04", "Tf09", "Tf0A", "Tf0B", "Tf0D",
            ],
            gpu: vec![
                "Tg05", "Tg0D", "Tg0L", "Tg0T", "Tg0f", "Tg0j", "Tg0G", "Tg0H", "Tg1U", "Tg1k",
                "Tg0K", "Tg0d", "Tg0e", "Tg0k", "Tf14", "Tf18", "Tf19", "Tf1A", "Tf24", "Tf28",
            ],
        }
    }
}

fn cpu_brand_string() -> String {
    let key = CString::new("machdep.cpu.brand_string").unwrap();
    let mut size: usize = 0;
    unsafe {
        sysctlbyname(
            key.as_ptr(),
            std::ptr::null_mut(),
            &mut size,
            std::ptr::null(),
            0,
        );
    }
    if size == 0 {
        return String::new();
    }
    let mut buf = vec![0u8; size];
    unsafe {
        sysctlbyname(
            key.as_ptr(),
            buf.as_mut_ptr() as *mut c_void,
            &mut size,
            std::ptr::null(),
            0,
        );
    }
    CStr::from_bytes_until_nul(&buf)
        .ok()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smc_param_struct_is_80_bytes() {
        assert_eq!(std::mem::size_of::<SmcParamStruct>(), 80);
    }
}
