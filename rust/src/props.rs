// props.rs - the Android system-property surface the HAL touches.
//
// There is exactly one: the bypass-charge state.  The node is the source of
// truth; the prop exists because init re-applies it to the node on every boot
// (configured in the init rc script).

use std::ffi::CString;
use std::os::raw::c_char;

use crate::constants::tran;

const PROP_VALUE_MAX: usize = 92;

#[cfg(target_os = "android")]
// SAFETY: these are libc/bionic symbol declarations; the declarations are
// sound because the caller upholds the pointer and NUL-termination contract
// documented below in read_prop/set_bypass_prop.
unsafe extern "C" {
    fn __system_property_get(name: *const c_char, value: *mut c_char) -> i32;
    fn __system_property_set(name: *const c_char, value: *const c_char) -> i32;
}

#[cfg(not(target_os = "android"))]
unsafe fn __system_property_get(_name: *const c_char, _value: *mut c_char) -> i32 {
    0
}

#[cfg(not(target_os = "android"))]
unsafe fn __system_property_set(_name: *const c_char, _value: *const c_char) -> i32 {
    0
}

fn read_prop(key: &str) -> Option<String> {
    let c = CString::new(key).ok()?;
    let mut buf = vec![0u8; PROP_VALUE_MAX];
    // SAFETY: c is a NUL-terminated CString alive for the call and buf is a
    // 92-byte stack array, which is the PROP_VALUE_MAX size bionic writes at
    // most one byte past; the return value bounds the truncation below.
    let n = unsafe { __system_property_get(c.as_ptr(), buf.as_mut_ptr() as *mut c_char) };
    if n <= 0 {
        return None;
    }
    buf.truncate(n as usize);
    String::from_utf8(buf).ok()
}

/// Centralized verbose-logging gate. The vendor property is an alias and
/// takes precedence; "1"/"true" enables, an unset/"0"/"false" value disables.
pub fn debug_enabled() -> bool {
    if let Some(value) = read_prop("persist.vendor.rianixia.debug") {
        return value == "1" || value == "true";
    }
    read_prop("persist.sys.rianixia.debug")
        .map(|value| value == "1" || value == "true")
        .unwrap_or(false)
}

pub fn is_bypass_prop_enabled() -> bool {
    read_prop(tran::BYPASS_PROP).map(|v| v == "1").unwrap_or(false)
}

pub fn set_bypass_prop(value: i32) {
    let key = match CString::new(tran::BYPASS_PROP) {
        Ok(k) => k,
        Err(_) => return,
    };
    let val = match CString::new(if value == 1 { "1" } else { "0" }) {
        Ok(v) => v,
        Err(_) => return,
    };
    // SAFETY: both CStrings are NUL-terminated and alive for the call.
    unsafe {
        __system_property_set(key.as_ptr(), val.as_ptr());
    }
}

pub fn set_bypass_support_prop(value: i32) {
    let key = match CString::new(tran::BYPASS_SUPPORT_PROP) {
        Ok(k) => k,
        Err(_) => return,
    };
    let val = match CString::new(if value == 1 { "1" } else { "0" }) {
        Ok(v) => v,
        Err(_) => return,
    };
    // SAFETY: both CStrings are NUL-terminated and alive for the call.
    unsafe {
        __system_property_set(key.as_ptr(), val.as_ptr());
    }
}

pub fn parse_oplus_major_version(raw: &str) -> Option<u32> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let major = trimmed.split('.').next()?;
    if major.is_empty() || !major.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    major.parse::<u32>().ok()
}

/// Legacy property-based OS guess.
///
/// Do NOT use this for OS/interface detection: the X6739 reports OS16 props
/// while running the OS15 `/vendor` V6 layout, so this returns a false
/// positive. The shipped HAL uses `crate::m0` (manifest path first) instead;
/// this function is retained only for source compatibility and is not called.
pub fn is_oplus_os16_or_newer() -> bool {
    for prop in ["ro.build.version.oplusrom.display", "ro.build.version.oplusrom"] {
        if let Some(val) = read_prop(prop) {
            if let Some(major) = parse_oplus_major_version(&val) {
                return major >= 16;
            }
        }
    }
    if let Some(api) = read_prop("ro.product.first_api_level").and_then(|v| v.parse::<i32>().ok()) {
        return api > 35;
    }
    true
}
