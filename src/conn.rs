use std::future::Future;
use std::net::IpAddr;
use std::pin::Pin;

use idevice::heartbeat::HeartbeatClient;
use idevice::lockdown::LockdownClient;
use idevice::pairing_file::PairingFile;
use idevice::provider::{IdeviceProvider, TcpProvider, UsbmuxdProvider};
use idevice::usbmuxd::{Connection, UsbmuxdAddr, UsbmuxdConnection, UsbmuxdDevice};
use idevice::{Idevice, IdeviceError, IdeviceService};
use serde::Serialize;

use crate::error::{IdtError, IdtResult};

pub const IDT_LABEL: &str = "com.starmoor.idevice-tools";

/// Keeps `com.apple.mobile.heartbeat` alive for direct Wi-Fi TCP Lockdown providers.
/// iOS `lockdownd` closes Wi-Fi Lockdown service sockets immediately unless an active
/// heartbeat (Marco/Polo) session is open.
#[derive(Debug)]
pub struct HeartbeatGuard {
    handle: tokio::task::JoinHandle<()>,
}

impl Drop for HeartbeatGuard {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

async fn start_tcp_heartbeat(provider: &TcpProvider) -> Option<HeartbeatGuard> {
    let mut hb = HeartbeatClient::connect(provider).await.ok()?;
    let mut interval = hb.get_marco(10).await.unwrap_or(10);
    if hb.send_polo().await.is_err() {
        return None;
    }
    let handle = tokio::spawn(async move {
        loop {
            match hb.get_marco(interval.saturating_add(5)).await {
                Ok(next) => {
                    interval = next.max(5);
                    if hb.send_polo().await.is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    });
    Some(HeartbeatGuard { handle })
}

/// Unified Lockdown/AFC/Service provider supporting both `usbmuxd` (USB or usbmuxd-tracked Wi-Fi)
/// and direct TCP/IP Wi-Fi Lockdown (`TcpProvider`, no `usbmuxd` required).
#[derive(Debug)]
pub enum IdtProvider {
    Usbmuxd(UsbmuxdProvider),
    Tcp {
        provider: TcpProvider,
        _heartbeat: Option<HeartbeatGuard>,
    },
}

impl IdeviceProvider for IdtProvider {
    fn connect(
        &self,
        port: u16,
    ) -> Pin<Box<dyn Future<Output = Result<Idevice, IdeviceError>> + Send>> {
        match self {
            IdtProvider::Usbmuxd(p) => p.connect(port),
            IdtProvider::Tcp { provider, .. } => provider.connect(port),
        }
    }

    fn label(&self) -> &str {
        match self {
            IdtProvider::Usbmuxd(p) => p.label(),
            IdtProvider::Tcp { provider, .. } => provider.label(),
        }
    }

    fn get_pairing_file(
        &self,
    ) -> Pin<Box<dyn Future<Output = Result<PairingFile, IdeviceError>> + Send>> {
        match self {
            IdtProvider::Usbmuxd(p) => p.get_pairing_file(),
            IdtProvider::Tcp { provider, .. } => provider.get_pairing_file(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TcpLockdownUri {
    pub addr: IpAddr,
    pub scope_id: Option<u32>,
    pub pairing_file: String,
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Parses a direct Wi-Fi Lockdown target URI:
/// `tcp://<ip>[:<port>]?pairing=<path_to_mobiledevicepairing>`
/// Supports IPv4 (e.g. `tcp://192.168.2.32?pairing=/tmp/dev.mobiledevicepairing`)
/// and bracketed IPv6 with optional numeric scope ID (e.g. `tcp://[fe80::1%5]?pairing=...`).
pub fn parse_tcp_lockdown_uri(raw: &str) -> IdtResult<Option<TcpLockdownUri>> {
    let Some(rest) = raw.strip_prefix("tcp://") else {
        return Ok(None);
    };
    let (host_part, query_part) = rest.split_once('?').ok_or_else(|| {
        IdtError::InvalidArg("tcp:// target requires ?pairing=<path_to_mobiledevicepairing>".into())
    })?;

    let mut pairing_file: Option<String> = None;
    for pair in query_part.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k == "pairing" || k == "pairing_file" {
                let decoded = percent_decode(v);
                if !decoded.is_empty() {
                    pairing_file = Some(decoded);
                }
            }
        }
    }
    let pairing_file = pairing_file.ok_or_else(|| {
        IdtError::InvalidArg("tcp:// target missing pairing=<path> query parameter".into())
    })?;

    let (addr, scope_id) = parse_host_ip(host_part)?;
    Ok(Some(TcpLockdownUri {
        addr,
        scope_id,
        pairing_file,
    }))
}

pub(crate) fn parse_host_ip(host_part: &str) -> IdtResult<(IpAddr, Option<u32>)> {
    let trimmed = host_part.trim();
    if trimmed.is_empty() {
        return Err(IdtError::InvalidArg("empty host in tcp:// target".into()));
    }
    let (ip_raw, scope_id) = if let Some(inner) = trimmed.strip_prefix('[') {
        let (inside, _after) = inner
            .split_once(']')
            .ok_or_else(|| IdtError::InvalidArg("unclosed '[' in IPv6 host".into()))?;
        if let Some((v6, scope)) = inside.split_once('%') {
            let sid = scope
                .parse::<u32>()
                .map_err(|_| IdtError::InvalidArg(format!("invalid IPv6 scope id: {scope}")))?;
            (v6, Some(sid))
        } else {
            (inside, None)
        }
    } else {
        // Strip optional :port for IPv4 if present
        let without_port = match trimmed.rsplit_once(':') {
            Some((h, p)) if !h.contains(':') && p.parse::<u16>().is_ok() => h,
            _ => trimmed,
        };
        if let Some((ip, scope)) = without_port.split_once('%') {
            let sid = scope
                .parse::<u32>()
                .map_err(|_| IdtError::InvalidArg(format!("invalid IPv6 scope id: {scope}")))?;
            (ip, Some(sid))
        } else {
            (without_port, None)
        }
    };

    let addr = ip_raw
        .parse::<IpAddr>()
        .map_err(|e| IdtError::InvalidArg(format!("invalid IP address '{ip_raw}': {e}")))?;
    Ok((addr, scope_id))
}

/// Formats a direct Wi-Fi Lockdown target URI accepted by `provider_for` and all `idt_*` C APIs.
pub fn format_tcp_lockdown_uri(host: &str, pairing_file: &str) -> String {
    let h = if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]")
    } else {
        host.to_string()
    };
    format!("tcp://{h}?pairing={pairing_file}")
}

/// Builds a direct Wi-Fi Lockdown `IdtProvider::Tcp` without requiring `usbmuxd`.
pub async fn tcp_provider_for(
    host: &str,
    pairing_file_path: &str,
) -> IdtResult<(IdtProvider, String)> {
    let (addr, scope_id) = parse_host_ip(host)?;
    let pairing_file = PairingFile::read_from_file(pairing_file_path)
        .map_err(|e| IdtError::Pairing(format!("failed to read {pairing_file_path}: {e}")))?;
    let udid_str = pairing_file
        .udid
        .clone()
        .unwrap_or_else(|| addr.to_string());
    let provider = TcpProvider {
        addr,
        scope_id,
        pairing_file,
        label: IDT_LABEL.to_string(),
    };
    let hb = start_tcp_heartbeat(&provider).await;
    Ok((
        IdtProvider::Tcp {
            provider,
            _heartbeat: hb,
        },
        udid_str,
    ))
}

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

pub async fn connect_usbmuxd() -> IdtResult<(UsbmuxdConnection, UsbmuxdAddr)> {
    let addr = discover_usbmuxd_addr();
    let conn = addr
        .connect(0)
        .await
        .map_err(|e| IdtError::Usbmuxd(format!("{e} (is usbmuxd running?)")))?;
    Ok((conn, addr))
}

pub async fn resolve_device(udid: Option<&str>) -> IdtResult<(UsbmuxdDevice, UsbmuxdAddr)> {
    let (mut mux, addr) = connect_usbmuxd().await?;
    let devices = mux
        .get_devices()
        .await
        .map_err(|e| IdtError::Usbmuxd(e.to_string()))?;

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
            .ok_or(IdtError::NoDevice)?
    } else {
        // Prefer USB-attached devices first.
        let usb = devices
            .iter()
            .find(|d| matches!(d.connection_type, Connection::Usb))
            .cloned();
        usb.or_else(|| devices.into_iter().next())
            .ok_or(IdtError::NoDevice)?
    };

    Ok((dev, addr))
}

/// Resolves an `IdtProvider` from an optional UDID or direct `tcp://<ip>?pairing=<path>` URI.
pub async fn provider_for(udid: Option<&str>) -> IdtResult<(IdtProvider, String)> {
    if let Some(raw) = udid {
        if let Some(uri) = parse_tcp_lockdown_uri(raw)? {
            let pairing_file = PairingFile::read_from_file(&uri.pairing_file)
                .map_err(|e| {
                    IdtError::Pairing(format!("failed to read {}: {e}", uri.pairing_file))
                })?;
            let udid_str = pairing_file
                .udid
                .clone()
                .unwrap_or_else(|| uri.addr.to_string());
            let provider = TcpProvider {
                addr: uri.addr,
                scope_id: uri.scope_id,
                pairing_file,
                label: IDT_LABEL.to_string(),
            };
            let hb = start_tcp_heartbeat(&provider).await;
            return Ok((
                IdtProvider::Tcp {
                    provider,
                    _heartbeat: hb,
                },
                udid_str,
            ));
        }
    }

    let (dev, addr) = resolve_device(udid).await?;
    let udid_str = dev.udid.clone();
    let provider = dev.to_provider(addr, IDT_LABEL);
    Ok((IdtProvider::Usbmuxd(provider), udid_str))
}

pub async fn list_devices() -> IdtResult<Vec<DeviceSummary>> {
    let (mut mux, addr) = connect_usbmuxd().await?;
    let devices = mux
        .get_devices()
        .await
        .map_err(|e| IdtError::Usbmuxd(e.to_string()))?;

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

        let provider = dev.to_provider(addr.clone(), IDT_LABEL);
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

pub async fn pair_device(udid: Option<&str>) -> IdtResult<String> {
    let (dev, addr) = resolve_device(udid).await?;
    let udid_str = dev.udid.clone();

    let (mut mux, _) = connect_usbmuxd().await?;
    let buid = mux
        .get_buid()
        .await
        .map_err(|e| IdtError::Usbmuxd(e.to_string()))?;
    let host_id = uuid::Uuid::new_v4().to_string().to_uppercase();

    let provider = dev.to_provider(addr, IDT_LABEL);
    let mut lc = LockdownClient::connect(&provider).await?;
    let pairing = lc
        .pair(host_id, buid, Some(IDT_LABEL))
        .await
        .map_err(|e| IdtError::Pairing(e.to_string()))?;

    let plist_bytes = pairing
        .serialize()
        .map_err(|e| IdtError::Pairing(e.to_string()))?;
    mux.save_pair_record(&udid_str, plist_bytes)
        .await
        .map_err(|e| IdtError::Usbmuxd(e.to_string()))?;

    Ok(udid_str)
}

pub async fn unpair_device(udid: Option<&str>) -> IdtResult<String> {
    let (dev, addr) = resolve_device(udid).await?;
    let udid_str = dev.udid.clone();

    let (mut mux, _) = connect_usbmuxd().await?;
    if let Ok(pf) = mux.get_pair_record(&udid_str).await {
        let provider = dev.to_provider(addr, IDT_LABEL);
        if let Ok(mut lc) = LockdownClient::connect(&provider).await {
            let _ = lc.unpair(pf.host_id).await;
        }
    }
    mux.delete_pair_record(&udid_str)
        .await
        .map_err(|e| IdtError::Usbmuxd(e.to_string()))?;

    Ok(udid_str)
}

/// Enables or disables wireless debugging / Wi-Fi connections via lockdownd
/// (domain: com.apple.mobile.wireless_lockdown).
pub async fn set_wifi_debugging(udid: Option<&str>, enabled: bool) -> IdtResult<()> {
    let (provider, _) = provider_for(udid).await?;
    let pf = provider.get_pairing_file().await?;
    let mut lc = LockdownClient::connect(&provider).await?;
    lc.start_session(&pf).await?;
    lc.set_value(
        "EnableWifiConnections",
        plist::Value::Boolean(enabled),
        Some("com.apple.mobile.wireless_lockdown"),
    )
    .await?;
    let _ = lc
        .set_value(
            "EnableWifiDebugging",
            plist::Value::Boolean(enabled),
            Some("com.apple.mobile.wireless_lockdown"),
        )
        .await;
    Ok(())
}

/// Exports the usbmuxd pairing record for the target device as a .mobiledevicepairing XML plist
/// (with UDID populated), suitable for SideStore / StikDebug / LiveContainer / Feather
/// and direct `tcp://<ip>?pairing=<path>` Wi-Fi Lockdown connections.
pub async fn export_pairing_file(udid: Option<&str>, output_path: &str) -> IdtResult<usize> {
    let (dev, _) = resolve_device(udid).await?;
    let udid_str = dev.udid.clone();

    let (mut mux, _) = connect_usbmuxd().await?;
    let mut pf = mux
        .get_pair_record(&udid_str)
        .await
        .map_err(|e| IdtError::Pairing(e.to_string()))?;
    if pf.udid.is_none() {
        pf.udid = Some(udid_str);
    }
    let bytes = pf
        .serialize()
        .map_err(|e| IdtError::Pairing(e.to_string()))?;
    tokio::fs::write(output_path, &bytes).await?;
    Ok(bytes.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_tcp_ipv4_uri() {
        let u = parse_tcp_lockdown_uri("tcp://192.168.2.32?pairing=/tmp/dev.mobiledevicepairing")
            .unwrap()
            .unwrap();
        assert_eq!(u.addr, "192.168.2.32".parse::<IpAddr>().unwrap());
        assert_eq!(u.scope_id, None);
        assert_eq!(u.pairing_file, "/tmp/dev.mobiledevicepairing");
    }

    #[test]
    fn parses_tcp_ipv6_with_scope() {
        let u = parse_tcp_lockdown_uri("tcp://[fe80::1%5]?pairing=/tmp/my%20pair.plist")
            .unwrap()
            .unwrap();
        assert_eq!(u.addr, "fe80::1".parse::<IpAddr>().unwrap());
        assert_eq!(u.scope_id, Some(5));
        assert_eq!(u.pairing_file, "/tmp/my pair.plist");
    }

    #[test]
    fn non_tcp_udid_returns_none() {
        assert!(parse_tcp_lockdown_uri("00008130-0011223344556677")
            .unwrap()
            .is_none());
    }

    #[test]
    fn tcp_uri_without_pairing_errors() {
        assert!(parse_tcp_lockdown_uri("tcp://192.168.2.32").is_err());
    }
}
