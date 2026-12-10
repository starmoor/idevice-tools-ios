use idevice::lockdown::LockdownClient;
use idevice::provider::UsbmuxdProvider;
use idevice::usbmuxd::{Connection, UsbmuxdAddr, UsbmuxdConnection, UsbmuxdDevice};
use idevice::IdeviceService;
use serde::Serialize;

use crate::error::{AptError, AptResult};

pub const APT_LABEL: &str = "com.starmoor.apple-tools";

#[derive(Debug, Clone, Serialize)]
pub struct DeviceSummary {
    pub udid: String,
    pub device_id: u32,
    pub connection_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub product_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub product_version: Option<String>,
}

fn discover_usbmuxd_addr() -> UsbmuxdAddr {
    if let Ok(addr) = UsbmuxdAddr::from_env_var() {
        if std::env::var_os("USBMUXD_SOCKET_ADDRESS").is_some() {
            return addr;
        }
    }

    #[cfg(unix)]
    {
        for p in ["/var/run/usbmuxd", "/var/jb/var/run/usbmuxd"] {
            if std::path::Path::new(p).exists() {
                return UsbmuxdAddr::UnixSocket(p.to_string());
            }
        }
        // Roothide stores jbroot under AppGroup or Bundle Application containers.
        for base in [
            "/private/var/mobile/Containers/Shared/AppGroup",
            "/private/var/containers/Bundle/Application",
        ] {
            if let Ok(entries) = std::fs::read_dir(base) {
                for entry in entries.flatten() {
                    let name = entry.file_name();
                    if name.to_string_lossy().starts_with(".jbroot-") {
                        let cand = entry.path().join("var/run/usbmuxd");
                        if cand.exists() {
                            return UsbmuxdAddr::UnixSocket(cand.to_string_lossy().into_owned());
                        }
                    }
                }
            }
        }
    }

    UsbmuxdAddr::default()
}

pub async fn connect_usbmuxd() -> AptResult<(UsbmuxdConnection, UsbmuxdAddr)> {
    let addr = discover_usbmuxd_addr();
    let conn = addr
        .connect(0)
        .await
        .map_err(|e| AptError::Usbmuxd(format!("{e} (is usbmuxd running?)")))?;
    Ok((conn, addr))
}

pub async fn resolve_device(udid: Option<&str>) -> AptResult<(UsbmuxdDevice, UsbmuxdAddr)> {
    let (mut mux, addr) = connect_usbmuxd().await?;
    let devices = mux
        .get_devices()
        .await
        .map_err(|e| AptError::Usbmuxd(e.to_string()))?;

    let dev = if let Some(want) = udid {
        let matching: Vec<UsbmuxdDevice> = devices
            .into_iter()
            .filter(|d| d.udid.eq_ignore_ascii_case(want))
            .collect();
        let usb = matching
            .iter()
            .find(|d| matches!(d.connection_type, Connection::Usb))
            .cloned();
        usb.or_else(|| matching.into_iter().next())
            .ok_or(AptError::NoDevice)?
    } else {
        // Prefer USB-attached devices first.
        let usb = devices
            .iter()
            .find(|d| matches!(d.connection_type, Connection::Usb))
            .cloned();
        usb.or_else(|| devices.into_iter().next())
            .ok_or(AptError::NoDevice)?
    };

    Ok((dev, addr))
}

pub async fn provider_for(udid: Option<&str>) -> AptResult<(UsbmuxdProvider, String)> {
    let (dev, addr) = resolve_device(udid).await?;
    let udid_str = dev.udid.clone();
    let provider = dev.to_provider(addr, APT_LABEL);
    Ok((provider, udid_str))
}

pub async fn list_devices() -> AptResult<Vec<DeviceSummary>> {
    let (mut mux, addr) = connect_usbmuxd().await?;
    let devices = mux
        .get_devices()
        .await
        .map_err(|e| AptError::Usbmuxd(e.to_string()))?;

    let mut out = Vec::with_capacity(devices.len());
    for dev in devices {
        let conn_type = match &dev.connection_type {
            Connection::Usb => "usb".to_string(),
            Connection::Network(_) => "network".to_string(),
            Connection::Unknown(s) => s.clone(),
        };
        let mut summary = DeviceSummary {
            udid: dev.udid.clone(),
            device_id: dev.device_id,
            connection_type: conn_type,
            name: None,
            product_type: None,
            product_version: None,
        };

        let provider = dev.to_provider(addr.clone(), APT_LABEL);
        if let Ok(mut lc) = LockdownClient::connect(&provider).await {
            if let Ok(v) = lc.get_value(Some("DeviceName"), None).await {
                summary.name = v.as_string().map(str::to_string);
            }
            if let Ok(v) = lc.get_value(Some("ProductType"), None).await {
                summary.product_type = v.as_string().map(str::to_string);
            }
            if let Ok(v) = lc.get_value(Some("ProductVersion"), None).await {
                summary.product_version = v.as_string().map(str::to_string);
            }
        }
        out.push(summary);
    }
    Ok(out)
}

pub async fn pair_device(udid: Option<&str>) -> AptResult<String> {
    let (dev, addr) = resolve_device(udid).await?;
    let udid_str = dev.udid.clone();

    let (mut mux, _) = connect_usbmuxd().await?;
    let buid = mux
        .get_buid()
        .await
        .map_err(|e| AptError::Usbmuxd(e.to_string()))?;
    let host_id = uuid::Uuid::new_v4().to_string().to_uppercase();

    let provider = dev.to_provider(addr, APT_LABEL);
    let mut lc = LockdownClient::connect(&provider).await?;
    let pairing = lc
        .pair(host_id, buid, Some(APT_LABEL))
        .await
        .map_err(|e| AptError::Pairing(e.to_string()))?;

    let plist_bytes = pairing
        .serialize()
        .map_err(|e| AptError::Pairing(e.to_string()))?;
    mux.save_pair_record(&udid_str, plist_bytes)
        .await
        .map_err(|e| AptError::Usbmuxd(e.to_string()))?;

    Ok(udid_str)
}

pub async fn unpair_device(udid: Option<&str>) -> AptResult<String> {
    let (dev, addr) = resolve_device(udid).await?;
    let udid_str = dev.udid.clone();

    let (mut mux, _) = connect_usbmuxd().await?;
    if let Ok(pf) = mux.get_pair_record(&udid_str).await {
        let provider = dev.to_provider(addr, APT_LABEL);
        if let Ok(mut lc) = LockdownClient::connect(&provider).await {
            let _ = lc.unpair(pf.host_id).await;
        }
    }
    mux.delete_pair_record(&udid_str)
        .await
        .map_err(|e| AptError::Usbmuxd(e.to_string()))?;

    Ok(udid_str)
}
