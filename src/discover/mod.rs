#[cfg(target_vendor = "apple")]
mod dnssd;
mod udp;

use serde::Serialize;

use crate::error::{IdtError, IdtResult};

pub const SERVICE_REMOTE_PAIRING: &str = "_remotepairing._tcp.local";
pub const SERVICE_APPLE_MOBDEV2: &str = "_apple-mobdev2._tcp.local";

/// Pluggable LAN discovery backend selector.
/// - `Auto`: Apple platforms try native `dns_sd` first and fall back to pure-Rust `udp`;
///   non-Apple platforms use `udp`.
/// - `DnsSd`: Apple system `mDNSResponder` (`libSystem` `dns_sd.h`).
/// - `Udp`: Pure-Rust ephemeral-port UDP mDNS queries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DiscoverBackend {
    #[default]
    Auto,
    DnsSd,
    Udp,
}

impl DiscoverBackend {
    pub fn from_str_name(raw: &str) -> IdtResult<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "auto" | "" => Ok(Self::Auto),
            "dnssd" | "dns-sd" | "dns_sd" => Ok(Self::DnsSd),
            "udp" => Ok(Self::Udp),
            other => Err(IdtError::InvalidArg(format!(
                "unknown discover backend '{other}' (expected auto, dnssd, or udp)"
            ))),
        }
    }

    pub fn from_env() -> Self {
        std::env::var("IDEVICE_TOOLS_DISCOVER_BACKEND")
            .ok()
            .and_then(|v| Self::from_str_name(&v).ok())
            .unwrap_or(Self::Auto)
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct LanDevice {
    pub name: String,
    pub service_type: String,
    pub protocol: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hostname: Option<String>,
    pub port: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ipv4: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ipv6: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub txt: Vec<String>,
}

pub(super) fn normalize_domain(raw: &str) -> String {
    raw.trim().trim_end_matches('.').to_string()
}

pub(super) fn normalize_service_type(raw: &str) -> Option<String> {
    let s = normalize_domain(raw);
    if s.is_empty() {
        return None;
    }
    if s.to_ascii_lowercase().ends_with(".local") {
        Some(s)
    } else {
        Some(format!("{s}.local"))
    }
}

pub(super) fn normalize_types(service_types: Vec<String>) -> Vec<String> {
    let mut types = Vec::new();
    for t in service_types {
        if let Some(norm) = normalize_service_type(&t) {
            if !types.iter().any(|x: &String| x.eq_ignore_ascii_case(&norm)) {
                types.push(norm);
            }
        }
    }
    if types.is_empty() {
        types.push(SERVICE_REMOTE_PAIRING.to_string());
        types.push(SERVICE_APPLE_MOBDEV2.to_string());
    }
    types
}

pub(super) fn classify_protocol(service_type: &str) -> String {
    let lc = service_type.to_ascii_lowercase();
    if lc.starts_with("_remotepairing._tcp") {
        "remotepairing".into()
    } else if lc.starts_with("_apple-mobdev2._tcp") {
        "lockdown".into()
    } else {
        "other".into()
    }
}

pub(super) fn parse_txt_bytes(raw: &[u8]) -> Vec<String> {
    let mut txts = Vec::new();
    let mut tp = 0usize;
    while tp < raw.len() {
        let slen = raw[tp] as usize;
        tp += 1;
        if tp + slen > raw.len() {
            break;
        }
        if slen > 0 {
            let s = String::from_utf8_lossy(&raw[tp..tp + slen]).into_owned();
            if !s.is_empty() {
                txts.push(s);
            }
        }
        tp += slen;
    }
    txts
}

pub(super) fn sort_devices(out: &mut [LanDevice]) {
    out.sort_by(|a, b| {
        a.protocol
            .cmp(&b.protocol)
            .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
    });
}

fn discover_lan_blocking(
    service_types: Vec<String>,
    timeout_ms: u64,
    backend: DiscoverBackend,
) -> IdtResult<Vec<LanDevice>> {
    match backend {
        DiscoverBackend::Udp => udp::discover_blocking(service_types, timeout_ms),
        DiscoverBackend::DnsSd => {
            #[cfg(target_vendor = "apple")]
            {
                dnssd::discover_blocking(service_types, timeout_ms)
            }
            #[cfg(not(target_vendor = "apple"))]
            {
                let _ = (service_types, timeout_ms);
                Err(IdtError::InvalidArg(
                    "dnssd backend is only available on Apple platforms".into(),
                ))
            }
        }
        DiscoverBackend::Auto => {
            #[cfg(target_vendor = "apple")]
            {
                match dnssd::discover_blocking(service_types.clone(), timeout_ms) {
                    Ok(devs) => Ok(devs),
                    Err(_) => udp::discover_blocking(service_types, timeout_ms),
                }
            }
            #[cfg(not(target_vendor = "apple"))]
            {
                udp::discover_blocking(service_types, timeout_ms)
            }
        }
    }
}

/// Discovers Apple devices on the local network using the configured backend
/// (`IDEVICE_TOOLS_DISCOVER_BACKEND` or `DiscoverBackend::Auto`).
pub async fn discover_lan_devices(
    service_types: Option<Vec<String>>,
    timeout_ms: u64,
) -> IdtResult<Vec<LanDevice>> {
    discover_lan_devices_with_backend(service_types, timeout_ms, DiscoverBackend::from_env()).await
}

/// Discovers Apple devices on the local network with an explicit backend selection.
pub async fn discover_lan_devices_with_backend(
    service_types: Option<Vec<String>>,
    timeout_ms: u64,
    backend: DiscoverBackend,
) -> IdtResult<Vec<LanDevice>> {
    let types = service_types.unwrap_or_default();
    tokio::task::spawn_blocking(move || discover_lan_blocking(types, timeout_ms, backend))
        .await
        .map_err(|e| IdtError::Internal(format!("mdns discovery task failed: {e}")))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_discover_backend_names() {
        assert_eq!(
            DiscoverBackend::from_str_name("auto").unwrap(),
            DiscoverBackend::Auto
        );
        assert_eq!(
            DiscoverBackend::from_str_name("dnssd").unwrap(),
            DiscoverBackend::DnsSd
        );
        assert_eq!(
            DiscoverBackend::from_str_name("dns-sd").unwrap(),
            DiscoverBackend::DnsSd
        );
        assert_eq!(
            DiscoverBackend::from_str_name("udp").unwrap(),
            DiscoverBackend::Udp
        );
        assert!(DiscoverBackend::from_str_name("bogus").is_err());
    }

}
