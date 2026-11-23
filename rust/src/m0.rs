// m0.rs - the OS/interface profile resolver (module M0 of the modular design).
//
// Detection is FILESYSTEM-FIRST by explicit lead directive: the VINTF manifest
// path decides which AIDL interface revision this HAL answers. No
// `ro.build.version.*` (or any other system property) is read here — the
// legacy props.rs detector false-positively classifies the OS15-layout X6739
// as OS16, so it is not a valid layout signal.
//
//   /odm/etc/vintf/manifest/manifest_oplus_charger_aidl.xml   -> OS16 (v11)
//   /vendor/etc/vintf/manifest/manifest_oplus_charger_aidl.xml -> OS15 (v6)
//   neither                                                   -> fail-safe OS16
//
// Transaction codes 1..130 are identical in both revisions, so the profile
// only changes the reserved-transaction answers and the getChgConfig codec.

use std::path::Path;
use std::sync::OnceLock;

pub const ODM_MANIFEST: &str =
    "/odm/etc/vintf/manifest/manifest_oplus_charger_aidl.xml";
pub const VENDOR_MANIFEST: &str =
    "/vendor/etc/vintf/manifest/manifest_oplus_charger_aidl.xml";

pub const OS15_VERSION: i32 = 6;
pub const OS15_HASH: &str = "ede5e600328119dbf1c38269f810a3fdce74029f";
pub const OS16_V11_VERSION: i32 = 11;
pub const OS16_V11_HASH: &str = "046dfc7a9ca30bfca848ced6e9474f47437b0db7";
pub const OS16_V9_VERSION: i32 = 9;
pub const OS16_V9_HASH: &str = "158dcbbfec4d4f60e5eef140694923c347514336";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApiFamily {
    Os15V6,
    Os16V9,
    Os16V11,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Profile {
    pub family: ApiFamily,
    pub version: i32,
    pub hash: &'static str,
}

impl Default for Profile {
    fn default() -> Self {
        // Fail safe to the stock OS16 surface: answering v6 with an OS16
        // framework would break VINTF stability in the worse direction.
        Self {
            family: ApiFamily::Unknown,
            version: OS16_V11_VERSION,
            hash: OS16_V11_HASH,
        }
    }
}

/// Pure resolver used by the unit tests and reusable by other modules.
/// `odm`/`vendor` are the manifest texts, not paths; `None` means absent.
pub fn profile_from_manifests(odm: Option<&str>, vendor: Option<&str>) -> Profile {
    if let Some(text) = odm {
        let version = version_from_str(text).unwrap_or(OS16_V11_VERSION);
        return match version {
            OS16_V9_VERSION => Profile {
                family: ApiFamily::Os16V9,
                version: OS16_V9_VERSION,
                hash: OS16_V9_HASH,
            },
            _ => Profile {
                family: ApiFamily::Os16V11,
                version: OS16_V11_VERSION,
                hash: OS16_V11_HASH,
            },
        };
    }
    if vendor.is_some() {
        return Profile {
            family: ApiFamily::Os15V6,
            version: OS15_VERSION,
            hash: OS15_HASH,
        };
    }
    Profile::default()
}

fn version_from_str(text: &str) -> Option<i32> {
    let start = text.find("<version>")? + "<version>".len();
    let end = start + text[start..].find("</version>")?;
    text[start..end].trim().parse::<i32>().ok()
}

/// Read the manifest paths once; no property access, no target execution.
pub fn detect() -> Profile {
    if let Ok(p) = std::env::var("OPLUS_CHARGER_PROFILE") {
        match p.as_str() {
            "os15_v6" => {
                return Profile {
                    family: ApiFamily::Os15V6,
                    version: OS15_VERSION,
                    hash: OS15_HASH,
                }
            }
            "os16_v9" => {
                return Profile {
                    family: ApiFamily::Os16V9,
                    version: OS16_V9_VERSION,
                    hash: OS16_V9_HASH,
                }
            }
            "os16_v11" => {
                return Profile {
                    family: ApiFamily::Os16V11,
                    version: OS16_V11_VERSION,
                    hash: OS16_V11_HASH,
                }
            }
            _ => {}
        }
    }
    let odm = if Path::new(ODM_MANIFEST).exists() {
        std::fs::read_to_string(ODM_MANIFEST).ok()
    } else {
        None
    };
    let vendor = if Path::new(VENDOR_MANIFEST).exists() {
        std::fs::read_to_string(VENDOR_MANIFEST).ok()
    } else {
        None
    };
    // A path that exists but cannot be read still counts as present: the
    // filesystem layout, not read access, is the detection signal.
    let odm_text = odm.or_else(|| {
        Path::new(ODM_MANIFEST)
            .exists()
            .then_some(String::new())
    });
    let vendor_text = vendor.or_else(|| {
        Path::new(VENDOR_MANIFEST)
            .exists()
            .then_some(String::new())
    });
    profile_from_manifests(odm_text.as_deref(), vendor_text.as_deref())
}

static PROFILE: OnceLock<Profile> = OnceLock::new();

/// Cached profile used by the binder dispatcher. Cached once per process:
/// VINTF manifests do not change while the HAL is running.
pub fn current_profile() -> &'static Profile {
    PROFILE.get_or_init(detect)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn odm_manifest_selects_os16_v11() {
        let p = profile_from_manifests(
            Some("<hal><version>11</version></hal>"),
            None,
        );
        assert_eq!(p.family, ApiFamily::Os16V11);
        assert_eq!(p.version, 11);
        assert_eq!(p.hash, OS16_V11_HASH);
    }

    #[test]
    fn vendor_manifest_selects_os15_v6() {
        let p = profile_from_manifests(None, Some("<hal><version>6</version></hal>"));
        assert_eq!(p.family, ApiFamily::Os15V6);
        assert_eq!(p.version, 6);
        assert_eq!(p.hash, OS15_HASH);
    }

    #[test]
    fn odm_wins_over_vendor() {
        let p = profile_from_manifests(
            Some("<hal><version>11</version></hal>"),
            Some("<hal><version>6</version></hal>"),
        );
        assert_eq!(p.version, 11);
    }

    #[test]
    fn v9_manifest_selects_its_hash() {
        let p = profile_from_manifests(Some("<hal><version>9</version></hal>"), None);
        assert_eq!(p.family, ApiFamily::Os16V9);
        assert_eq!(p.version, 9);
        assert_eq!(p.hash, OS16_V9_HASH);
    }

    #[test]
    fn missing_manifests_fail_safe_to_os16() {
        let p = profile_from_manifests(None, None);
        assert_eq!(p.family, ApiFamily::Unknown);
        assert_eq!(p.version, 11);
        assert_eq!(p.hash, OS16_V11_HASH);
    }
}
