use std::path::{Path, PathBuf};

use idevice::IdeviceService;
use serde::{Deserialize, Serialize};

use crate::conn::{export_pairing_file, resolve_device, set_wifi_debugging};
use crate::error::{IdtError, IdtResult};
use crate::tunnel::{
    remote_pair_usb, DEFAULT_REMOTE_HOSTNAME, DEFAULT_REMOTE_PAIRING_PORT,
};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WirelessDeviceRecord {
    pub udid: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alias: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    #[serde(default = "default_rp_port")]
    pub rsd_port: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lockdown_pairing: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rsd_pairing: Option<String>,
    #[serde(default = "default_hostname")]
    pub hostname: String,
}

fn default_rp_port() -> u16 {
    DEFAULT_REMOTE_PAIRING_PORT
}

fn default_hostname() -> String {
    DEFAULT_REMOTE_HOSTNAME.to_string()
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct StoreFile {
    #[serde(default)]
    devices: Vec<WirelessDeviceRecord>,
}

#[derive(Debug, Clone, Serialize)]
pub struct WirelessSetupReport {
    pub record: WirelessDeviceRecord,
    pub wifi_debug_enabled: bool,
    pub lockdown_exported: bool,
    pub rsd_paired: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rsd_error: Option<String>,
}

/// Returns the base directory for saved wireless device records and pairing files.
/// Honors `IDEVICE_TOOLS_DIR` if set, otherwise `$HOME/.config/idevice-tools`.
pub fn store_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("IDEVICE_TOOLS_DIR") {
        let trimmed = dir.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        let trimmed = home.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed).join(".config/idevice-tools");
        }
    }
    PathBuf::from("/tmp/idevice-tools")
}

fn devices_json_path(base: &Path) -> PathBuf {
    base.join("devices.json")
}

fn pairings_dir(base: &Path) -> PathBuf {
    base.join("pairings")
}

fn sanitize_filename(raw: &str) -> String {
    raw.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

fn load_store_from(base: &Path) -> IdtResult<StoreFile> {
    let path = devices_json_path(base);
    if !path.exists() {
        return Ok(StoreFile::default());
    }
    let bytes = std::fs::read(&path)?;
    let parsed: StoreFile = serde_json::from_slice(&bytes)?;
    Ok(parsed)
}

fn save_store_to(base: &Path, store: &StoreFile) -> IdtResult<()> {
    std::fs::create_dir_all(base)?;
    let path = devices_json_path(base);
    let tmp = base.join("devices.json.tmp");
    let json = serde_json::to_vec_pretty(store)?;
    std::fs::write(&tmp, json)?;
    std::fs::rename(&tmp, &path)?;
    Ok(())
}

/// Lists all saved wireless device records.
pub fn list_wireless_devices() -> IdtResult<Vec<WirelessDeviceRecord>> {
    list_wireless_devices_in(&store_dir())
}

pub fn list_wireless_devices_in(base: &Path) -> IdtResult<Vec<WirelessDeviceRecord>> {
    Ok(load_store_from(base)?.devices)
}

/// Looks up a saved wireless device by alias, UDID, device_name, or saved host IP (case-insensitive).
pub fn find_wireless_device(query: &str) -> IdtResult<Option<WirelessDeviceRecord>> {
    find_wireless_device_in(&store_dir(), query)
}

pub fn find_wireless_device_in(
    base: &Path,
    query: &str,
) -> IdtResult<Option<WirelessDeviceRecord>> {
    let q = query.trim();
    if q.is_empty() {
        return Ok(None);
    }
    let store = load_store_from(base)?;
    let found = store.devices.into_iter().find(|d| {
        d.udid.eq_ignore_ascii_case(q)
            || d.alias.as_deref().is_some_and(|a| a.eq_ignore_ascii_case(q))
            || d.host.as_deref().is_some_and(|h| h.eq_ignore_ascii_case(q))
            || d.device_name
                .as_deref()
                .is_some_and(|n| n.eq_ignore_ascii_case(q))
    });
    Ok(found)
}

/// Resolves a pairing file automatically when `--pairing-file` is omitted:
/// 1) Match by explicit `key` (alias, UDID, or host IP)
/// 2) If `key` has no match and exactly one saved device has the requested pairing type, use it.
pub fn resolve_pairing_file(key: Option<&str>, for_rsd: bool) -> IdtResult<Option<String>> {
    resolve_pairing_file_in(&store_dir(), key, for_rsd)
}

pub fn resolve_pairing_file_in(
    base: &Path,
    key: Option<&str>,
    for_rsd: bool,
) -> IdtResult<Option<String>> {
    let pick = |d: &WirelessDeviceRecord| -> Option<String> {
        let candidate = if for_rsd {
            d.rsd_pairing.as_deref()
        } else {
            d.lockdown_pairing.as_deref()
        };
        candidate
            .filter(|p| !p.is_empty() && Path::new(p).exists())
            .map(str::to_string)
    };

    if let Some(k) = key {
        if let Some(rec) = find_wireless_device_in(base, k)? {
            if let Some(p) = pick(&rec) {
                return Ok(Some(p));
            }
        }
    }

    let store = load_store_from(base)?;
    let mut candidates: Vec<String> = store.devices.iter().filter_map(pick).collect();
    if candidates.len() == 1 {
        return Ok(candidates.pop());
    }
    Ok(None)
}

/// Inserts or updates a wireless device record in the store.
pub fn upsert_wireless_device(record: WirelessDeviceRecord) -> IdtResult<WirelessDeviceRecord> {
    upsert_wireless_device_in(&store_dir(), record)
}

pub fn upsert_wireless_device_in(
    base: &Path,
    record: WirelessDeviceRecord,
) -> IdtResult<WirelessDeviceRecord> {
    let mut store = load_store_from(base)?;
    if let Some(existing) = store
        .devices
        .iter_mut()
        .find(|d| d.udid.eq_ignore_ascii_case(&record.udid))
    {
        if record.alias.is_some() {
            existing.alias = record.alias.clone();
        }
        if record.device_name.is_some() {
            existing.device_name = record.device_name.clone();
        }
        if record.host.is_some() {
            existing.host = record.host.clone();
        }
        if record.rsd_port != 0 {
            existing.rsd_port = record.rsd_port;
        }
        if record.lockdown_pairing.is_some() {
            existing.lockdown_pairing = record.lockdown_pairing.clone();
        }
        if record.rsd_pairing.is_some() {
            existing.rsd_pairing = record.rsd_pairing.clone();
        }
        if !record.hostname.is_empty() {
            existing.hostname = record.hostname.clone();
        }
        let updated = existing.clone();
        save_store_to(base, &store)?;
        return Ok(updated);
    }

    store.devices.push(record.clone());
    save_store_to(base, &store)?;
    Ok(record)
}

/// Sets or updates the saved IP/host (and optional RSD port) for a stored wireless device.
pub fn set_wireless_host(
    id_or_alias: &str,
    host: &str,
    port: Option<u16>,
) -> IdtResult<WirelessDeviceRecord> {
    set_wireless_host_in(&store_dir(), id_or_alias, host, port)
}

pub fn set_wireless_host_in(
    base: &Path,
    id_or_alias: &str,
    host: &str,
    port: Option<u16>,
) -> IdtResult<WirelessDeviceRecord> {
    let mut store = load_store_from(base)?;
    let Some(existing) = store.devices.iter_mut().find(|d| {
        d.udid.eq_ignore_ascii_case(id_or_alias)
            || d.alias
                .as_deref()
                .is_some_and(|a| a.eq_ignore_ascii_case(id_or_alias))
            || d.device_name
                .as_deref()
                .is_some_and(|n| n.eq_ignore_ascii_case(id_or_alias))
    }) else {
        return Err(IdtError::InvalidArg(format!(
            "wireless device '{id_or_alias}' not found in store"
        )));
    };
    existing.host = Some(host.trim().to_string());
    if let Some(p) = port.filter(|&p| p != 0) {
        existing.rsd_port = p;
    }
    let updated = existing.clone();
    save_store_to(base, &store)?;
    Ok(updated)
}

/// Removes a saved wireless device record (and its managed pairing files inside the store).
pub fn forget_wireless_device(id_or_alias: &str) -> IdtResult<bool> {
    forget_wireless_device_in(&store_dir(), id_or_alias)
}

pub fn forget_wireless_device_in(base: &Path, id_or_alias: &str) -> IdtResult<bool> {
    let mut store = load_store_from(base)?;
    let before = store.devices.len();
    let pdir = pairings_dir(base);
    let mut removed = Vec::new();
    store.devices.retain(|d| {
        let matches = d.udid.eq_ignore_ascii_case(id_or_alias)
            || d.alias
                .as_deref()
                .is_some_and(|a| a.eq_ignore_ascii_case(id_or_alias))
            || d.host
                .as_deref()
                .is_some_and(|h| h.eq_ignore_ascii_case(id_or_alias));
        if matches {
            removed.push(d.clone());
            false
        } else {
            true
        }
    });
    if store.devices.len() == before {
        return Ok(false);
    }
    for d in removed {
        for p in [d.lockdown_pairing, d.rsd_pairing].into_iter().flatten() {
            let path = Path::new(&p);
            if path.starts_with(&pdir) {
                let _ = std::fs::remove_file(path);
            }
        }
    }
    save_store_to(base, &store)?;
    Ok(true)
}

/// One-shot USB wireless onboarding:
/// 1) Enables Wi-Fi debugging via lockdownd
/// 2) Exports `.mobiledevicepairing` into the local store
/// 3) Performs USB `remote_pairing` (iOS 17+) and saves `.rp.plist` into the local store
/// 4) Persists the device record (`devices.json`) for zero-flag wireless reconnection
pub async fn setup_wireless_device(
    udid: Option<&str>,
    alias: Option<&str>,
    host: Option<&str>,
) -> IdtResult<WirelessSetupReport> {
    let base = store_dir();
    let pdir = pairings_dir(&base);
    tokio::fs::create_dir_all(&pdir).await?;

    let (dev, addr) = resolve_device(udid).await?;
    let udid_str = dev.udid.clone();

    let mut device_name: Option<String> = None;
    let provider = dev.to_provider(addr, crate::conn::IDT_LABEL);
    if let Ok(mut lc) = idevice::lockdown::LockdownClient::connect(&provider).await {
        if let Ok(v) = lc.get_value(Some("DeviceName"), None).await {
            device_name = v.as_string().map(str::to_string);
        }
    }

    // 1. Enable Wi-Fi connections & debugging
    let wifi_debug_enabled = set_wifi_debugging(Some(&udid_str), true).await.is_ok();

    // 2. Export .mobiledevicepairing
    let stem = sanitize_filename(&udid_str);
    let lockdown_path = pdir.join(format!("{stem}.mobiledevicepairing"));
    let lockdown_str = lockdown_path.to_string_lossy().into_owned();
    export_pairing_file(Some(&udid_str), &lockdown_str).await?;

    // 3. Pair for iOS 17+ remote_pairing RSD (best-effort so iOS <= 16 devices still succeed)
    let rsd_path = pdir.join(format!("{stem}.rp.plist"));
    let rsd_str = rsd_path.to_string_lossy().into_owned();
    let (rsd_paired, rsd_error, saved_rsd) =
        match remote_pair_usb(Some(&udid_str), &rsd_str, DEFAULT_REMOTE_HOSTNAME).await {
            Ok(()) => (true, None, Some(rsd_str)),
            Err(e) => (false, Some(e.to_string()), None),
        };

    let record = upsert_wireless_device_in(
        &base,
        WirelessDeviceRecord {
            udid: udid_str,
            alias: alias.map(str::to_string),
            device_name,
            host: host.map(str::to_string),
            rsd_port: DEFAULT_REMOTE_PAIRING_PORT,
            lockdown_pairing: Some(lockdown_str),
            rsd_pairing: saved_rsd,
            hostname: DEFAULT_REMOTE_HOSTNAME.to_string(),
        },
    )?;

    Ok(WirelessSetupReport {
        record,
        wifi_debug_enabled,
        lockdown_exported: true,
        rsd_paired,
        rsd_error,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_store_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "idt-store-test-{tag}-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn upsert_find_set_host_and_forget_roundtrip() {
        let base = temp_store_dir("roundtrip");
        let pdir = pairings_dir(&base);
        std::fs::create_dir_all(&pdir).unwrap();
        let ld_file = pdir.join("udid1.mobiledevicepairing");
        let rp_file = pdir.join("udid1.rp.plist");
        std::fs::write(&ld_file, b"ld").unwrap();
        std::fs::write(&rp_file, b"rp").unwrap();

        let rec = WirelessDeviceRecord {
            udid: "00008130-AAAA".into(),
            alias: Some("ipad".into()),
            device_name: Some("My iPad".into()),
            host: Some("192.168.2.32".into()),
            rsd_port: 49152,
            lockdown_pairing: Some(ld_file.to_string_lossy().into_owned()),
            rsd_pairing: Some(rp_file.to_string_lossy().into_owned()),
            hostname: DEFAULT_REMOTE_HOSTNAME.into(),
        };
        upsert_wireless_device_in(&base, rec).unwrap();

        assert_eq!(list_wireless_devices_in(&base).unwrap().len(), 1);
        assert!(find_wireless_device_in(&base, "ipad").unwrap().is_some());
        assert!(find_wireless_device_in(&base, "192.168.2.32")
            .unwrap()
            .is_some());

        // Auto-resolve pairing files by host or single-device fallback
        assert_eq!(
            resolve_pairing_file_in(&base, Some("192.168.2.32"), false).unwrap(),
            Some(ld_file.to_string_lossy().into_owned())
        );
        assert_eq!(
            resolve_pairing_file_in(&base, Some("unknown-host"), true).unwrap(),
            Some(rp_file.to_string_lossy().into_owned())
        );

        let updated = set_wireless_host_in(&base, "ipad", "100.64.0.9", Some(50000)).unwrap();
        assert_eq!(updated.host.as_deref(), Some("100.64.0.9"));
        assert_eq!(updated.rsd_port, 50000);

        assert!(forget_wireless_device_in(&base, "ipad").unwrap());
        assert!(list_wireless_devices_in(&base).unwrap().is_empty());
        assert!(!ld_file.exists());
        assert!(!rp_file.exists());

        let _ = std::fs::remove_dir_all(&base);
    }
}
