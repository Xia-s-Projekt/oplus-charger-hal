// json_config.rs - the ColorOS 16 `getChgConfig` config batch and handshake.
//
// Wire contract (verified against the shipped OS16 HAL, see
// /mnt/project/RomTools/ROM_WORKDIR/cos16/port_audit/findings/charger_interface.md):
//   * transaction 128, `getChgConfig(flag, extra, callname)`;
//   * the first AIDL argument is declared `ChgFuncFlag` on OS16 and `int32_t`
//     on OS15, but both are written with AParcel_writeInt32, so the numeric
//     value is the entire wire contract. `ChgFuncFlag` below is an i32
//     newtype and its from_wire/to_wire are exact inverses for every i32.
//   * flag 30 returns the 19-key `{"Update":{...}}` batch consumed by
//     OplusBatteryService; flag 31 with extra "30" is the OS-version
//     handshake ("0" on OS16+, "-1" on OS15).
//
// Key names and their order are taken from commit 0238de6 and were checked
// against the 19 key strings present in the shipped
// vendor.oplus.hardware.charger-V11-service .rodata. No serde dependency:
// the reply is one deterministic format string, so key order is explicit.
//
// Detection policy: this module is pure. It never reads system properties —
// the OS15/OS16 decision is a caller-supplied interface version (M0 profile
// in #a77's design). The legacy 3-argument dispatcher entry point uses a
// manifest-path helper below that mirrors M0's contract without props.

/// AIDL `ChgFuncFlag`, represented exactly as the int32 carried on the wire.
///
/// The generated OS16 C++ signature is
/// `getChgConfig(ChgFuncFlag, const std::string&, int, std::string*)`; OS15
/// uses `int32_t` in the same position. AIDL enums are int32-backed and the
/// generated `BpCharger` calls `AParcel_writeInt32` for this argument in both
/// builds, so preserving the raw i32 is sufficient for wire compatibility.
/// Unrecognised values round-trip unchanged rather than being rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(transparent)]
pub struct ChgFuncFlag(pub i32);

impl ChgFuncFlag {
    /// OS16 config batch (`getChgConfig(30, ...)`).
    pub const GET_UPDATE: Self = Self(30);
    /// OS16 version handshake (`getChgConfig(31, "30", callname)`).
    pub const GET_HANDSHAKE: Self = Self(31);

    // Legacy OS15 flags implemented by ChargerManual.cpp::getChgConfig.
    pub const LEGACY_TECHNOLOGY: Self = Self(0);
    pub const LEGACY_WATTS: Self = Self(1);
    pub const LEGACY_CPA_WATTS: Self = Self(4);
    pub const LEGACY_SUPER_SPEED: Self = Self(6);
    pub const BYPASS_STATUS: Self = Self(0x18);
    pub const BYPASS_SUPPORT: Self = Self(0x19);

    /// Interpret a parcel int32. Infallible: unknown flags remain themselves.
    #[inline]
    pub const fn from_wire(value: i32) -> Self {
        Self(value)
    }

    /// Put the flag back on the parcel. Inverse of `from_wire` for all i32.
    #[inline]
    pub const fn to_wire(self) -> i32 {
        self.0
    }
}

/// Live values that populate the OS16 `Update` batch.
///
/// Kept as plain i32s so this module is pure: the caller reads nodes and
/// caches, then hands the numbers here. Field names mirror the JSON keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UpdateInputs {
    pub battery_rm: i32,
    pub otg_online: i32,
    pub usb_status: i32,
    pub pps_charge_power: i32,
    pub fast_charge: i32,
    pub bms_status: i32,
    pub ui_icon_type: i32,
    pub ui_power: i32,
    pub cpa_power: i32,
    pub is_support_speed_charge: i32,
    pub bypass_chg_status: i32,
    pub battery_fcc: i32,
}

/// Build the 19-key `{"Update":{...}}` batch for `getChgConfig(30, ...)`.
///
/// `pps_charging` is derived from `pps_charge_power > 0`, matching the
/// implementation in commit 0238de6. `notifyCode`, `shortCHwStatus`,
/// `shortIcOtpStatus`, `wlsAdapterPower` and `chargeTimeRemaining` are the
/// fixed values 0, 0, 0, 0 and -1; `enableTx` is the literal "disable".
pub fn build_update_json(v: &UpdateInputs) -> String {
    let pps_charging = i32::from(v.pps_charge_power > 0);
    format!(
        concat!(
            "{{\"Update\":{{",
            "\"notifyCode\":0,",
            "\"batteryRm\":{},",
            "\"shortCHwStatus\":0,",
            "\"shortIcOtpStatus\":0,",
            "\"otgOnline\":{},",
            "\"usbStatus\":{},",
            "\"ppsCharging\":{},",
            "\"ppsChargePower\":{},",
            "\"fastCharge\":{},",
            "\"enableTx\":\"disable\",",
            "\"wlsAdapterPower\":0,",
            "\"bmsStatus\":{},",
            "\"uiIconType\":{},",
            "\"uiPower\":{},",
            "\"cpaPower\":{},",
            "\"isSupportSpeedCharge\":{},",
            "\"bypassChgStatus\":{},",
            "\"chargeTimeRemaining\":-1,",
            "\"batteryFcc\":{}",
            "}}}}"
        ),
        v.battery_rm,
        v.otg_online,
        v.usb_status,
        pps_charging,
        v.pps_charge_power,
        v.fast_charge,
        v.bms_status,
        v.ui_icon_type,
        v.ui_power,
        v.cpa_power,
        v.is_support_speed_charge,
        v.bypass_chg_status,
        v.battery_fcc,
    )
}

/// Reply to `getChgConfig(31, extra, callname)` given the resolved AIDL
/// interface version. Versions 9 and 11 are the OS16 family and answer "0";
/// OS15 v6 answers "-1". The callname is accepted for AIDL signature parity
/// and is not interpreted by either codec, matching commit 0238de6.
pub fn handshake_response(extra: &str, _callname: i32, interface_version: i32) -> &'static str {
    if extra == "30" && interface_version >= 9 {
        "0"
    } else {
        "-1"
    }
}

/// Interface version for the legacy 3-argument dispatcher entry point.
///
/// Mirrors the M0 profile contract owned by #a77, with no property reads:
/// an `/odm` VINTF manifest means the stock OS16 layout (v11), an `/vendor`
/// manifest means the OS15 layout (v6), and absence fails safe to OS16 v11.
/// The versioned entry point in `charger/mod.rs` should be preferred once M0
/// is wired into the dispatcher.
pub fn manifest_interface_version() -> i32 {
    const O16: &str = "/odm/etc/vintf/manifest/manifest_oplus_charger_aidl.xml";
    const O15: &str = "/vendor/etc/vintf/manifest/manifest_oplus_charger_aidl.xml";
    if std::path::Path::new(O16).exists() {
        11
    } else if std::path::Path::new(O15).exists() {
        6
    } else {
        11
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chg_func_flag_is_the_wire_integer() {
        for raw in [0i32, 1, 4, 6, 0x18, 0x19, 30, 31, -1, 12345, i32::MAX] {
            assert_eq!(ChgFuncFlag::from_wire(raw).to_wire(), raw);
        }
        assert_eq!(ChgFuncFlag::GET_UPDATE.to_wire(), 30);
        assert_eq!(ChgFuncFlag::GET_HANDSHAKE.to_wire(), 31);
    }

    fn sample() -> UpdateInputs {
        UpdateInputs {
            battery_rm: 4321,
            otg_online: 0,
            usb_status: 1,
            pps_charge_power: 0,
            fast_charge: 1,
            bms_status: 2,
            ui_icon_type: 2,
            ui_power: 67,
            cpa_power: 67,
            is_support_speed_charge: 1,
            bypass_chg_status: 0,
            battery_fcc: 5000,
        }
    }

    #[test]
    fn update_json_has_all_nineteen_keys_in_order() {
        let s = build_update_json(&sample());
        let expected = concat!(
            "{\"Update\":{",
            "\"notifyCode\":0,",
            "\"batteryRm\":4321,",
            "\"shortCHwStatus\":0,",
            "\"shortIcOtpStatus\":0,",
            "\"otgOnline\":0,",
            "\"usbStatus\":1,",
            "\"ppsCharging\":0,",
            "\"ppsChargePower\":0,",
            "\"fastCharge\":1,",
            "\"enableTx\":\"disable\",",
            "\"wlsAdapterPower\":0,",
            "\"bmsStatus\":2,",
            "\"uiIconType\":2,",
            "\"uiPower\":67,",
            "\"cpaPower\":67,",
            "\"isSupportSpeedCharge\":1,",
            "\"bypassChgStatus\":0,",
            "\"chargeTimeRemaining\":-1,",
            "\"batteryFcc\":5000",
            "}}"
        );
        assert_eq!(s, expected);
        // 20 quotes-colons = the outer "Update" plus the 19 inner keys.
        assert_eq!(s.matches("\":").count() - 1, 19);
    }

    #[test]
    fn pps_charging_derived_from_power() {
        let mut v = sample();
        v.pps_charge_power = 5;
        let s = build_update_json(&v);
        assert!(s.contains("\"ppsCharging\":1,"));
        assert!(s.contains("\"ppsChargePower\":5,"));
    }

    #[test]
    fn handshake_uses_interface_version_not_properties() {
        assert_eq!(handshake_response("30", 1, 11), "0");
        assert_eq!(handshake_response("30", 1, 9), "0");
        assert_eq!(handshake_response("30", 1, 6), "-1");
        assert_eq!(handshake_response("30", 2, 11), "0");
        assert_eq!(handshake_response("", 1, 11), "-1");
    }
}
