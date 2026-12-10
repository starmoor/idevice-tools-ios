use idevice::diagnostics_relay::DiagnosticsRelayClient;
use idevice::lockdown::LockdownClient;
use idevice::provider::IdeviceProvider;
use idevice::IdeviceService;
use plist::Value;
use serde::Serialize;

use crate::conn::provider_for;
use crate::error::AptResult;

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
    pub model_number: Option<String>,
    pub region_info: Option<String>,
    pub product_version: Option<String>,
    pub build_version: Option<String>,
    pub cpu_architecture: Option<String>,
    pub serial_number: Option<String>,
    pub ecid: Option<u64>,
    pub chip_id: Option<u64>,
    pub board_id: Option<u64>,
    pub activation_state: Option<String>,
    pub wifi_address: Option<String>,
    pub bluetooth_address: Option<String>,
    pub time_zone: Option<String>,
    pub paired: bool,
    pub battery: BatteryReport,
    pub disk: DiskReport,
}

fn dict_str(d: &plist::Dictionary, k: &str) -> Option<String> {
    d.get(k).and_then(|v| v.as_string()).map(str::to_string)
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

pub async fn battery_report(udid: Option<&str>) -> AptResult<BatteryReport> {
    let (provider, _) = provider_for(udid).await?;
    let mut lc = LockdownClient::connect(&provider).await?;
    if let Ok(pf) = provider.get_pairing_file().await {
        let _ = lc.start_session(&pf).await;
    }
    Ok(read_battery_with_provider(&provider, &mut lc).await)
}

pub async fn inspect_device(udid: Option<&str>) -> AptResult<InspectReport> {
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
    if paired {
        if let Ok(Value::Dictionary(dd)) = lc.get_value(None, Some("com.apple.disk_usage")).await {
            disk.total_disk_bytes = dict_u64(&dd, "TotalDiskCapacity");
            disk.total_data_bytes = dict_u64(&dd, "TotalDataCapacity");
            disk.available_data_bytes = dict_u64(&dd, "TotalDataAvailable")
                .or_else(|| dict_u64(&dd, "AmountDataAvailable"));
            disk.total_system_bytes = dict_u64(&dd, "TotalSystemCapacity");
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
        model_number: dict_str(&d, "ModelNumber"),
        region_info: dict_str(&d, "RegionInfo"),
        product_version: dict_str(&d, "ProductVersion"),
        build_version: dict_str(&d, "BuildVersion"),
        cpu_architecture: dict_str(&d, "CPUArchitecture"),
        serial_number: dict_str(&d, "SerialNumber"),
        ecid: dict_u64(&d, "UniqueChipID"),
        chip_id: dict_u64(&d, "ChipID"),
        board_id: dict_u64(&d, "BoardId"),
        activation_state: dict_str(&d, "ActivationState"),
        wifi_address: dict_str(&d, "WiFiAddress"),
        bluetooth_address: dict_str(&d, "BluetoothAddress"),
        time_zone: dict_str(&d, "TimeZone"),
        paired,
        battery,
        disk,
    })
}
