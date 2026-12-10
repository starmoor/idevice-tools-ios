use base64::Engine;
use idevice::diagnostics_relay::DiagnosticsRelayClient;
use idevice::lockdown::LockdownClient;
use idevice::provider::IdeviceProvider;
use idevice::IdeviceService;
use plist::Value;
use serde::Serialize;
use serde_json::{Map as JsonMap, Number as JsonNumber, Value as JsonValue};

use crate::conn::provider_for;
use crate::error::{IdtError, IdtResult};

#[derive(Debug, Clone, Serialize, Default)]
pub struct BatteryReport {
    pub current_capacity: Option<i64>,
    pub is_charging: Option<bool>,
    pub external_connected: Option<bool>,
    pub fully_charged: Option<bool>,
    pub cycle_count: Option<i64>,
    pub design_capacity_mah: Option<i64>,
    pub nominal_charge_capacity_mah: Option<i64>,
    pub raw_max_capacity_mah: Option<i64>,
    pub health_percent: Option<f64>,
    pub temperature_c: Option<f64>,
    pub voltage_mv: Option<i64>,
    pub instant_amperage_ma: Option<i64>,
    pub adapter_watts: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub battery_serial: Option<String>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct DiskReport {
    pub total_disk_bytes: Option<u64>,
    pub total_data_bytes: Option<u64>,
    pub available_data_bytes: Option<u64>,
    pub total_system_bytes: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct InspectReport {
    pub udid: String,
    pub device_name: Option<String>,
    pub product_type: Option<String>,
    pub hardware_model: Option<String>,
    pub hardware_platform: Option<String>,
    pub model_number: Option<String>,
    pub region_info: Option<String>,
    pub device_color: Option<String>,
    pub enclosure_color: Option<String>,
    pub product_version: Option<String>,
    pub build_version: Option<String>,
    pub cpu_architecture: Option<String>,
    pub serial_number: Option<String>,
    pub ecid: Option<u64>,
    pub chip_id: Option<u64>,
    pub board_id: Option<u64>,
    pub imei: Option<String>,
    pub iccid: Option<String>,
    pub phone_number: Option<String>,
    pub activation_state: Option<String>,
    pub password_protected: Option<bool>,
    pub wifi_address: Option<String>,
    pub bluetooth_address: Option<String>,
    pub time_zone: Option<String>,
    pub wifi_sync_enabled: Option<bool>,
    pub backup_encrypted: Option<bool>,
    pub icloud_backup_enabled: Option<bool>,
    pub paired: bool,
    pub battery: BatteryReport,
    pub disk: DiskReport,
}

fn dict_str(d: &plist::Dictionary, k: &str) -> Option<String> {
    d.get(k)
        .and_then(|v| v.as_string())
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn dict_i64(d: &plist::Dictionary, k: &str) -> Option<i64> {
    d.get(k).and_then(|v| v.as_signed_integer())
}

fn dict_u64(d: &plist::Dictionary, k: &str) -> Option<u64> {
    d.get(k).and_then(|v| v.as_unsigned_integer())
}

fn dict_bool(d: &plist::Dictionary, k: &str) -> Option<bool> {
    d.get(k).and_then(|v| v.as_boolean())
}

fn find_i64_recursive(val: &Value, key: &str) -> Option<i64> {
    match val {
        Value::Dictionary(d) => {
            if let Some(v) = d.get(key).and_then(|v| v.as_signed_integer()) {
                return Some(v);
            }
            for (_, child) in d.iter() {
                if let Some(found) = find_i64_recursive(child, key) {
                    return Some(found);
                }
            }
            None
        }
        Value::Array(arr) => {
            for child in arr {
                if let Some(found) = find_i64_recursive(child, key) {
                    return Some(found);
                }
            }
            None
        }
        _ => None,
    }
}

fn find_str_recursive(val: &Value, key: &str) -> Option<String> {
    match val {
        Value::Dictionary(d) => {
            if let Some(v) = d.get(key).and_then(|v| v.as_string()) {
                if !v.is_empty() {
                    return Some(v.to_string());
                }
            }
            for (_, child) in d.iter() {
                if let Some(found) = find_str_recursive(child, key) {
                    return Some(found);
                }
            }
            None
        }
        Value::Array(arr) => {
            for child in arr {
                if let Some(found) = find_str_recursive(child, key) {
                    return Some(found);
                }
            }
            None
        }
        _ => None,
    }
}

/// Convert an arbitrary Apple plist value into a JSON value.
/// Binary `Data` payloads are encoded as standard base64 strings.
pub fn plist_to_json(val: &Value) -> JsonValue {
    match val {
        Value::Array(arr) => JsonValue::Array(arr.iter().map(plist_to_json).collect()),
        Value::Dictionary(dict) => {
            let mut map = JsonMap::with_capacity(dict.len());
            for (k, v) in dict.iter() {
                map.insert(k.clone(), plist_to_json(v));
            }
            JsonValue::Object(map)
        }
        Value::Boolean(b) => JsonValue::Bool(*b),
        Value::Data(bytes) => {
            JsonValue::String(base64::engine::general_purpose::STANDARD.encode(bytes))
        }
        Value::Date(dt) => JsonValue::String(dt.to_xml_format()),
        Value::Real(f) => JsonNumber::from_f64(*f)
            .map(JsonValue::Number)
            .unwrap_or(JsonValue::Null),
        Value::Integer(i) => {
            if let Some(u) = i.as_unsigned() {
                JsonValue::Number(JsonNumber::from(u))
            } else if let Some(s) = i.as_signed() {
                JsonValue::Number(JsonNumber::from(s))
            } else {
                JsonValue::Null
            }
        }
        Value::String(s) => JsonValue::String(s.clone()),
        Value::Uid(u) => JsonValue::Number(JsonNumber::from(u.get())),
        _ => JsonValue::Null,
    }
}

async fn read_battery_with_provider(
    provider: &impl IdeviceProvider,
    lc: &mut LockdownClient,
) -> BatteryReport {
    let mut rep = BatteryReport::default();

    if let Ok(Value::Dictionary(d)) = lc.get_value(None, Some("com.apple.mobile.battery")).await {
        rep.current_capacity = dict_i64(&d, "BatteryCurrentCapacity");
        rep.is_charging = dict_bool(&d, "BatteryIsCharging");
        rep.external_connected = dict_bool(&d, "ExternalConnected");
        rep.fully_charged = dict_bool(&d, "FullyCharged");
    }

    if let Ok(mut diag) = DiagnosticsRelayClient::connect(provider).await {
        if let Ok(Some(ioreg)) = diag.ioregistry(None, Some("AppleSmartBattery"), None).await {
            let root = Value::Dictionary(ioreg);
            rep.cycle_count = find_i64_recursive(&root, "CycleCount");
            rep.design_capacity_mah = find_i64_recursive(&root, "DesignCapacity");
            rep.nominal_charge_capacity_mah = find_i64_recursive(&root, "NominalChargeCapacity");
            rep.raw_max_capacity_mah = find_i64_recursive(&root, "AppleRawMaxCapacity");
            rep.voltage_mv = find_i64_recursive(&root, "Voltage");
            rep.instant_amperage_ma = find_i64_recursive(&root, "InstantAmperage");
            rep.adapter_watts = find_i64_recursive(&root, "Watts");
            rep.battery_serial = find_str_recursive(&root, "Serial");
            if let Some(temp_raw) = find_i64_recursive(&root, "Temperature") {
                // AppleSmartBattery reports temperature in 0.01 deg C.
                rep.temperature_c = Some((temp_raw as f64) / 100.0);
            }
            if let (Some(design), Some(nom)) = (
                rep.design_capacity_mah,
                rep.nominal_charge_capacity_mah.or(rep.raw_max_capacity_mah),
            ) {
                if design > 0 {
                    let pct = (nom as f64) * 100.0 / (design as f64);
                    rep.health_percent = Some((pct * 10.0).round() / 10.0);
                }
            }
        }
        let _ = diag.goodbye().await;
    }

    rep
}

pub async fn battery_report(udid: Option<&str>) -> IdtResult<BatteryReport> {
    let (provider, _) = provider_for(udid).await?;
    let mut lc = LockdownClient::connect(&provider).await?;
    if let Ok(pf) = provider.get_pairing_file().await {
        let _ = lc.start_session(&pf).await;
    }
    Ok(read_battery_with_provider(&provider, &mut lc).await)
}

pub async fn inspect_device(udid: Option<&str>) -> IdtResult<InspectReport> {
    let (provider, udid_str) = provider_for(udid).await?;
    let mut lc = LockdownClient::connect(&provider).await?;

    let paired = if let Ok(pf) = provider.get_pairing_file().await {
        lc.start_session(&pf).await.is_ok()
    } else {
        false
    };

    let all = lc.get_value(None, None).await?;
    let d = all.as_dictionary().cloned().unwrap_or_default();

    let mut disk = DiskReport::default();
    let mut wifi_sync_enabled = None;
    let mut backup_encrypted = None;
    let mut icloud_backup_enabled = None;

    if paired {
        if let Ok(Value::Dictionary(dd)) = lc.get_value(None, Some("com.apple.disk_usage")).await {
            disk.total_disk_bytes = dict_u64(&dd, "TotalDiskCapacity");
            disk.total_data_bytes = dict_u64(&dd, "TotalDataCapacity");
            disk.available_data_bytes = dict_u64(&dd, "TotalDataAvailable")
                .or_else(|| dict_u64(&dd, "AmountDataAvailable"));
            disk.total_system_bytes = dict_u64(&dd, "TotalSystemCapacity");
        }
        if let Ok(Value::Dictionary(wd)) = lc
            .get_value(None, Some("com.apple.mobile.wireless_lockdown"))
            .await
        {
            wifi_sync_enabled = dict_bool(&wd, "EnableWifiConnections");
        }
        if let Ok(Value::Dictionary(bd)) =
            lc.get_value(None, Some("com.apple.mobile.backup")).await
        {
            backup_encrypted = dict_bool(&bd, "WillEncrypt");
            icloud_backup_enabled = dict_bool(&bd, "CloudBackupEnabled");
        }
    }

    let battery = if paired {
        read_battery_with_provider(&provider, &mut lc).await
    } else {
        BatteryReport::default()
    };

    Ok(InspectReport {
        udid: udid_str,
        device_name: dict_str(&d, "DeviceName"),
        product_type: dict_str(&d, "ProductType"),
        hardware_model: dict_str(&d, "HardwareModel"),
        hardware_platform: dict_str(&d, "HardwarePlatform"),
        model_number: dict_str(&d, "ModelNumber"),
        region_info: dict_str(&d, "RegionInfo"),
        device_color: dict_str(&d, "DeviceColor"),
        enclosure_color: dict_str(&d, "DeviceEnclosureColor"),
        product_version: dict_str(&d, "ProductVersion"),
        build_version: dict_str(&d, "BuildVersion"),
        cpu_architecture: dict_str(&d, "CPUArchitecture"),
        serial_number: dict_str(&d, "SerialNumber"),
        ecid: dict_u64(&d, "UniqueChipID"),
        chip_id: dict_u64(&d, "ChipID"),
        board_id: dict_u64(&d, "BoardId"),
        imei: dict_str(&d, "InternationalMobileEquipmentIdentity"),
        iccid: dict_str(&d, "IntegratedCircuitCardIdentity"),
        phone_number: dict_str(&d, "PhoneNumber"),
        activation_state: dict_str(&d, "ActivationState"),
        password_protected: dict_bool(&d, "PasswordProtected"),
        wifi_address: dict_str(&d, "WiFiAddress"),
        bluetooth_address: dict_str(&d, "BluetoothAddress"),
        time_zone: dict_str(&d, "TimeZone"),
        wifi_sync_enabled,
        backup_encrypted,
        icloud_backup_enabled,
        paired,
        battery,
        disk,
    })
}

/// Read an arbitrary lockdown domain and/or key as JSON.
pub async fn lockdown_get(
    udid: Option<&str>,
    domain: Option<&str>,
    key: Option<&str>,
) -> IdtResult<JsonValue> {
    let (provider, _) = provider_for(udid).await?;
    let mut lc = LockdownClient::connect(&provider).await?;
    if let Ok(pf) = provider.get_pairing_file().await {
        let _ = lc.start_session(&pf).await;
    }
    let val = lc.get_value(key, domain).await?;
    Ok(plist_to_json(&val))
}

/// Rename the connected device via lockdown `DeviceName`.
pub async fn set_device_name(udid: Option<&str>, new_name: &str) -> IdtResult<()> {
    let trimmed = new_name.trim();
    if trimmed.is_empty() {
        return Err(IdtError::InvalidArg("device name cannot be empty".into()));
    }
    let (provider, _) = provider_for(udid).await?;
    let mut lc = LockdownClient::connect(&provider).await?;
    let pf = provider
        .get_pairing_file()
        .await
        .map_err(|e| IdtError::Pairing(e.to_string()))?;
    lc.start_session(&pf)
        .await
        .map_err(|e| IdtError::Pairing(e.to_string()))?;
    lc.set_value("DeviceName", Value::String(trimmed.to_string()), None)
        .await?;
    Ok(())
}

/// Query MobileGestalt keys via DiagnosticsRelay.
pub async fn diag_mobilegestalt(
    udid: Option<&str>,
    keys: Vec<String>,
) -> IdtResult<JsonValue> {
    if keys.is_empty() {
        return Err(IdtError::InvalidArg(
            "at least one MobileGestalt key is required".into(),
        ));
    }
    let (provider, _) = provider_for(udid).await?;
    let mut diag = DiagnosticsRelayClient::connect(&provider).await?;
    let res = diag.mobilegestalt(Some(keys)).await?;
    let _ = diag.goodbye().await;
    match res {
        Some(dict) => Ok(plist_to_json(&Value::Dictionary(dict))),
        None => Ok(JsonValue::Object(JsonMap::new())),
    }
}

/// Query an IORegistry entry via DiagnosticsRelay.
pub async fn diag_ioregistry(
    udid: Option<&str>,
    plane: Option<&str>,
    name: Option<&str>,
    class: Option<&str>,
) -> IdtResult<JsonValue> {
    let (provider, _) = provider_for(udid).await?;
    let mut diag = DiagnosticsRelayClient::connect(&provider).await?;
    let res = diag.ioregistry(plane, name, class).await?;
    let _ = diag.goodbye().await;
    match res {
        Some(dict) => Ok(plist_to_json(&Value::Dictionary(dict))),
        None => Ok(JsonValue::Object(JsonMap::new())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plist_to_json_handles_all_variants() {
        let mut dict = plist::Dictionary::new();
        dict.insert("str".into(), Value::String("hello".into()));
        dict.insert("int".into(), Value::Integer(42.into()));
        dict.insert("neg".into(), Value::Integer((-7).into()));
        dict.insert("bool".into(), Value::Boolean(true));
        dict.insert("data".into(), Value::Data(vec![1, 2, 3]));
        dict.insert(
            "arr".into(),
            Value::Array(vec![Value::String("a".into()), Value::Real(1.5)]),
        );

        let j = plist_to_json(&Value::Dictionary(dict));
        assert_eq!(j["str"], "hello");
        assert_eq!(j["int"], 42);
        assert_eq!(j["neg"], -7);
        assert_eq!(j["bool"], true);
        assert_eq!(j["data"], "AQID");
        assert_eq!(j["arr"][0], "a");
        assert_eq!(j["arr"][1], 1.5);
    }

    #[test]
    fn find_recursive_helpers_descend_nested_dicts() {
        let mut inner = plist::Dictionary::new();
        inner.insert("CycleCount".into(), Value::Integer(179.into()));
        inner.insert("Serial".into(), Value::String("BAT123".into()));
        let mut outer = plist::Dictionary::new();
        outer.insert("Child".into(), Value::Dictionary(inner));
        let root = Value::Dictionary(outer);

        assert_eq!(find_i64_recursive(&root, "CycleCount"), Some(179));
        assert_eq!(find_str_recursive(&root, "Serial").as_deref(), Some("BAT123"));
        assert_eq!(find_i64_recursive(&root, "Missing"), None);
    }
}
