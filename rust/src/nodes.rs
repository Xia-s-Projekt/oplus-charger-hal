// nodes.rs - the node I/O helpers. Every one of these mirrors the C++
// open()/read()/atoi() sequence exactly, including the failure sentinels and
// the retry-the-secondary-node-on-parse-failure quirk.

use std::fs;
use std::io::{Read, Write};

use crate::constants::{K_IO_ERROR, K_READ_ERROR, K_WRITE_ERROR};

// atoi() semantics: leading whitespace, optional sign, digits, stop at the
// first non-digit.  An unparseable buffer yields 0, which is what C's atoi
// returns; the C++ code compares that against kParseError (INT32_MIN) and
// so never takes the parse-failure branch.
pub fn c_atoi(buf: &[u8]) -> i32 {
    let mut i = 0;
    while i < buf.len()
        && (buf[i] == b' ' || buf[i] == b'\t' || buf[i] == b'\n' || buf[i] == b'\r')
    {
        i += 1;
    }
    let mut neg = false;
    if i < buf.len() && (buf[i] == b'+' || buf[i] == b'-') {
        neg = buf[i] == b'-';
        i += 1;
    }
    let mut v: i64 = 0;
    while i < buf.len() && buf[i].is_ascii_digit() {
        v = v * 10 + (buf[i] - b'0') as i64;
        i += 1;
    }
    let v = if neg { -v } else { v };
    v.clamp(i32::MIN as i64, i32::MAX as i64) as i32
}

/// One open/read/atoi. Err carries the HAL sentinel.
fn read_int_once(path: &str) -> Result<i32, i32> {
    let mut file = match fs::File::open(path) {
        Ok(f) => f,
        Err(_) => return Err(K_READ_ERROR),
    };
    let mut buf = [0u8; 16];
    let n = match file.read(&mut buf) {
        Ok(n) => n,
        Err(_) => return Err(K_IO_ERROR),
    };
    // read() returns usize in Rust, unlike ssize_t in the C implementation
    // mirrors, so a negative length is not a separate failure mode here.
    Ok(c_atoi(&buf[..n]))
}

/// readNodeInt(primary, secondary): open primary, fall back to secondary on
/// open failure, and on a parse failure retry the secondary once.
pub fn read_node_int(primary: &str, secondary: Option<&str>) -> i32 {
    let fd_primary = fs::File::open(primary).ok();
    let mut file = match fd_primary {
        Some(f) => f,
        None => match secondary.and_then(|s| fs::File::open(s).ok()) {
            Some(f) => f,
            None => return K_READ_ERROR,
        },
    };
    let mut buf = [0u8; 16];
    let n = match file.read(&mut buf) {
        Ok(n) => n,
        Err(_) => return K_IO_ERROR,
    };
    let value = c_atoi(&buf[..n]);
    if value != K_READ_ERROR {
        return value;
    }
    // atoi() returned INT32_MIN: the C++ code retries the secondary node.
    let sec = match secondary {
        Some(s) => s,
        None => return K_READ_ERROR,
    };
    match read_int_once(sec) {
        Ok(v) => {
            if v == K_READ_ERROR {
                K_READ_ERROR
            } else {
                v
            }
        }
        Err(e) => e,
    }
}

pub fn read_node_int_single(path: &str) -> i32 {
    match read_int_once(path) {
        Ok(v) if v != K_READ_ERROR => v,
        Ok(_) => K_READ_ERROR,
        Err(e) => e,
    }
}

/// readNodeStr: the first path that opens and reads wins.  A read() failure
/// moves on to the next path, unlike readNodeStrSingle which returns "".
pub fn read_node_str(primary: &str, secondary: Option<&str>) -> String {
    for path in [Some(primary), secondary].into_iter().flatten() {
        if let Some(s) = read_str_raw(path) {
            return s;
        }
    }
    String::new()
}

pub fn read_node_str_single(path: &str) -> String {
    read_str_raw(path).unwrap_or_default()
}

/// None = the open or the read failed; Some("") = the node read back empty.
fn read_str_raw(path: &str) -> Option<String> {
    let mut file = fs::File::open(path).ok()?;
    let mut buf = [0u8; 256];
    let n = file.read(&mut buf).ok()?;
    let end = n.min(255);
    Some(String::from_utf8_lossy(&buf[..end]).into_owned())
}

/// writeNode: length must be 1..16, else -1.
pub fn write_node(primary: &str, secondary: Option<&str>, value: &str) -> i32 {
    let bytes = value.as_bytes();
    if bytes.is_empty() || bytes.len() > 16 {
        return -1;
    }
    let file = fs::OpenOptions::new()
        .write(true)
        .open(primary)
        .ok()
        .or_else(|| secondary.and_then(|s| fs::OpenOptions::new().write(true).open(s).ok()));
    let mut file = match file {
        Some(f) => f,
        None => return K_READ_ERROR,
    };
    match file.write(bytes) {
        Ok(n) => n as i32,
        Err(_) => K_WRITE_ERROR,
    }
}

/// readIntPath: the plain single-node read the hand-written methods use.
pub fn read_int_path(path: &str) -> i32 {
    match read_int_once(path) {
        Ok(v) if v != K_READ_ERROR => v,
        Ok(_) => K_READ_ERROR,
        Err(e) => e,
    }
}

pub fn read_string_path(path: &str) -> String {
    read_node_str_single(path)
}

pub fn write_string_path(path: &str, value: &str) -> bool {
    let mut file = match fs::OpenOptions::new().write(true).open(path) {
        Ok(f) => f,
        Err(_) => return false,
    };
    match file.write(value.as_bytes()) {
        Ok(n) => n == value.len(),
        Err(_) => false,
    }
}

pub fn node_exists(path: &str) -> bool {
    fs::metadata(path).is_ok()
}

/// The getters clamp the sentinels to 0 before answering.
pub fn clamp0(v: i32) -> i32 {
    if is_error(v) {
        0
    } else {
        v
    }
}

pub fn is_error(v: i32) -> bool {
    v == K_READ_ERROR || v == K_IO_ERROR
}

/// Real accessibility probe: `Ok` only when the node exists and can be opened
/// in the requested mode. A failure carries the HAL read sentinel — no
/// synthetic success is ever produced here.
pub fn probe_node(path: &str, write: bool) -> Result<(), i32> {
    let ok = if write {
        fs::OpenOptions::new().write(true).open(path).is_ok()
    } else {
        fs::File::open(path).is_ok()
    };
    if ok {
        Ok(())
    } else {
        Err(K_READ_ERROR)
    }
}

/// Read one int after a real probe. A missing/unreadable node propagates
/// `K_READ_ERROR` instead of a fabricated default value.
pub fn read_int_probed(path: &str) -> i32 {
    if let Err(e) = probe_node(path, false) {
        return e;
    }
    read_int_path(path)
}

/// Read a primary/secondary node pair after real probes. When neither path is
/// accessible the error propagates; otherwise the normal fallback order applies.
pub fn read_int_pair_probed(primary: &str, secondary: Option<&str>) -> i32 {
    let primary_ok = probe_node(primary, false).is_ok();
    let secondary_ok = secondary.map_or(false, |s| probe_node(s, false).is_ok());
    if !primary_ok && !secondary_ok {
        return K_READ_ERROR;
    }
    read_node_int(primary, secondary)
}

/// Write after real probes. If neither path is writable this is a real
/// `K_READ_ERROR`, never a simulated byte count.
pub fn write_node_probed(primary: &str, secondary: Option<&str>, value: &str) -> i32 {
    let accessible = probe_node(primary, true).is_ok()
        || secondary.map_or(false, |s| probe_node(s, true).is_ok());
    if !accessible {
        return K_READ_ERROR;
    }
    write_node(primary, secondary, value)
}

/// Canonical MTK charger sysfs nodes and their real presence probes. These are
/// the paths the legacy HAL uses on the MediaTek platform; availability on a
/// given target is decided by the probe, never assumed from the OS name.
pub mod mtk {
    use super::probe_node;

    pub const BYPASS_CHARGER: &str = "/sys/devices/platform/charger/bypass_charger";
    pub const PUMP_EXPRESS: &str = "/sys/devices/platform/charger/Pump_Express";
    pub const ADAPTER_CAPACITY: &str = "/sys/devices/platform/charger/adapter_capacity";
    pub const FAST_CHG_INDICATOR: &str = "/sys/devices/platform/charger/fast_chg_indicator";
    pub const OTG_CTL: &str = "/sys/devices/platform/odm/odm:tran_battery/OTG_CTL";

    pub const NODES: &[(&str, &str)] = &[
        ("bypass_charger", BYPASS_CHARGER),
        ("pump_express", PUMP_EXPRESS),
        ("adapter_capacity", ADAPTER_CAPACITY),
        ("fast_chg_indicator", FAST_CHG_INDICATOR),
        ("otg_ctl", OTG_CTL),
    ];

    /// Probe one logical MTK node. `None` means the node is not accessible.
    pub fn probe(logical: &str) -> Option<&'static str> {
        NODES
            .iter()
            .find(|(name, _)| *name == logical)
            .and_then(|(_, path)| probe_node(path, false).ok().map(|_| *path))
    }

    /// Probe all canonical nodes; returns (accessible, missing) logical names.
    pub fn probe_all() -> (Vec<&'static str>, Vec<&'static str>) {
        let mut present = Vec::new();
        let mut missing = Vec::new();
        for (name, _) in NODES {
            if probe(name).is_some() {
                present.push(*name);
            } else {
                missing.push(*name);
            }
        }
        (present, missing)
    }
}
