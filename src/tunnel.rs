use idevice::core_device_proxy::CoreDeviceProxy;
use idevice::lockdown::LockdownClient;
use idevice::mobile_image_mounter::ImageMounter;
use idevice::provider::RsdProvider;
use idevice::remote_pairing::{
    connect_tls_psk_tunnel_native, RemotePairingClient, RemotePairingLockdownService,
    RpPairingFile, RpPairingSocket,
};
use idevice::rsd::RsdHandshake;
use idevice::tcp::handle::AdapterHandle;
use idevice::{IdeviceService, RsdService};
use serde::Serialize;

use crate::conn::provider_for;
use crate::error::{IdtError, IdtResult};

pub struct RsdTunnel {
    pub adapter: AdapterHandle,
    pub handshake: RsdHandshake,
    pub rsd_port: u16,
}

impl RsdTunnel {
    pub async fn connect<T: RsdService>(&mut self) -> IdtResult<T> {
        let svc = self.handshake.connect(&mut self.adapter).await?;
        Ok(svc)
    }
}

pub const DEFAULT_REMOTE_PAIRING_PORT: u16 = 49152;
pub const DEFAULT_REMOTE_HOSTNAME: &str = "idevice-tools";

#[derive(Debug, Clone, Copy)]
pub struct RemoteTarget<'a> {
    pub host: &'a str,
    pub port: u16,
    pub pairing_file: &'a str,
    pub hostname: &'a str,
}

#[derive(Debug, Clone, Copy)]
pub enum RsdTarget<'a> {
    Usb(Option<&'a str>),
    Remote(RemoteTarget<'a>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RsdUri {
    pub host: String,
    pub port: u16,
    pub pairing_file: String,
    pub hostname: String,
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

/// Parses a wireless CoreDevice RSD URI:
/// `rsd://<host>[:<port>]?pairing=<path>[&hostname=<name>]`
/// Defaults to port `49152` and hostname `idevice-tools`.
pub fn parse_rsd_uri(raw: &str) -> IdtResult<Option<RsdUri>> {
    let Some(rest) = raw.strip_prefix("rsd://") else {
        return Ok(None);
    };
    let (host_port, query_part) = rest.split_once('?').ok_or_else(|| {
        IdtError::InvalidArg("rsd:// target requires ?pairing=<path_to_rp_pairing_file>".into())
    })?;

    let mut pairing_file: Option<String> = None;
    let mut hostname = DEFAULT_REMOTE_HOSTNAME.to_string();
    for pair in query_part.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            let decoded = percent_decode(v);
            match k {
                "pairing" | "pairing_file" if !decoded.is_empty() => pairing_file = Some(decoded),
                "hostname" if !decoded.is_empty() => hostname = decoded,
                _ => {}
            }
        }
    }
    let pairing_file = pairing_file.ok_or_else(|| {
        IdtError::InvalidArg("rsd:// target missing pairing=<path> query parameter".into())
    })?;

    let trimmed = host_port.trim();
    if trimmed.is_empty() {
        return Err(IdtError::InvalidArg("empty host in rsd:// target".into()));
    }

    let (host, port) = if let Some(inner) = trimmed.strip_prefix('[') {
        let (inside, after) = inner
            .split_once(']')
            .ok_or_else(|| IdtError::InvalidArg("unclosed '[' in IPv6 host".into()))?;
        let port = if let Some(pstr) = after.strip_prefix(':') {
            pstr.parse::<u16>()
                .map_err(|_| IdtError::InvalidArg(format!("invalid port: {pstr}")))?
        } else {
            DEFAULT_REMOTE_PAIRING_PORT
        };
        (inside.to_string(), port)
    } else if let Some((h, pstr)) = trimmed.rsplit_once(':') {
        if !h.contains(':') {
            let port = pstr
                .parse::<u16>()
                .map_err(|_| IdtError::InvalidArg(format!("invalid port: {pstr}")))?;
            (h.to_string(), port)
        } else {
            (trimmed.to_string(), DEFAULT_REMOTE_PAIRING_PORT)
        }
    } else {
        (trimmed.to_string(), DEFAULT_REMOTE_PAIRING_PORT)
    };

    Ok(Some(RsdUri {
        host,
        port,
        pairing_file,
        hostname,
    }))
}

/// Opens a pure-userspace CoreDevice RSD tunnel over either USB (`usbmuxd` + `CoreDeviceProxy`)
/// or TCP/IP (`remote_pairing` + TLS-PSK over Wi-Fi LAN / Tailscale).
pub async fn open_rsd_tunnel_for(target: RsdTarget<'_>) -> IdtResult<RsdTunnel> {
    match target {
        RsdTarget::Usb(udid) => open_rsd_tunnel(udid).await,
        RsdTarget::Remote(rt) => {
            open_rsd_tunnel_remote(rt.host, rt.port, rt.pairing_file, rt.hostname).await
        }
    }
}

/// Opens a pure-userspace CoreDeviceProxy TCP/IPv6 tunnel and performs the RSD handshake.
/// If `udid` is an `rsd://<host>[:<port>]?pairing=<path>` URI, connects wirelessly via `remote_pairing`.
/// Works on iOS 17+ without requiring a host kernel utun interface.
pub async fn open_rsd_tunnel(udid: Option<&str>) -> IdtResult<RsdTunnel> {
    if let Some(raw) = udid {
        if let Some(uri) = parse_rsd_uri(raw)? {
            return open_rsd_tunnel_remote(
                &uri.host,
                uri.port,
                &uri.pairing_file,
                &uri.hostname,
            )
            .await;
        }
    }
    let (provider, _) = provider_for(udid).await?;
    let proxy = CoreDeviceProxy::connect(&provider).await?;
    let rsd_port = proxy.tunnel_info().server_rsd_port;
    let mut adapter = proxy.create_software_tunnel()?.to_async_handle();
    let stream = adapter.connect_to_service_port(rsd_port).await?;
    let handshake = RsdHandshake::new(stream).await?;
    Ok(RsdTunnel {
        adapter,
        handshake,
        rsd_port,
    })
}

/// Pairs with an iOS/iPadOS device over USB lockdown (`com.apple.dt.remotepairingdeviced.lockdown`)
/// and saves the `RpPairingFile` for subsequent Wi-Fi / Tailscale remote connections.
pub async fn remote_pair_usb(
    udid: Option<&str>,
    pairing_file_path: &str,
    hostname: &str,
) -> IdtResult<()> {
    let (provider, _) = provider_for(udid).await?;
    let svc = RemotePairingLockdownService::connect(&provider).await?;
    let mut rp = svc.into_client(hostname)?;
    let mut pairing_file = RpPairingFile::generate(hostname);
    rp.connect(&mut pairing_file, || async { "000000".to_string() })
        .await?;
    if let Some(parent) = std::path::Path::new(pairing_file_path).parent() {
        if !parent.as_os_str().is_empty() {
            let _ = tokio::fs::create_dir_all(parent).await;
        }
    }
    pairing_file.write_to_file(pairing_file_path).await?;
    Ok(())
}

/// Opens a pure-userspace CoreDevice RSD tunnel over TCP/IP (Wi-Fi LAN or Tailscale)
/// using `remote_pairing` + native TLS-PSK (no OpenSSL, no kernel utun required).
pub async fn open_rsd_tunnel_remote(
    host: &str,
    port: u16,
    pairing_file_path: &str,
    hostname: &str,
) -> IdtResult<RsdTunnel> {
    let mut pairing_file = if tokio::fs::try_exists(pairing_file_path)
        .await
        .unwrap_or(false)
    {
        RpPairingFile::read_from_file(pairing_file_path).await?
    } else {
        RpPairingFile::generate(hostname)
    };

    let addr = format!("{host}:{port}");
    let stream = tokio::net::TcpStream::connect(&addr).await?;
    let mut rp = RemotePairingClient::new(RpPairingSocket::new(stream), hostname);
    rp.connect(&mut pairing_file, || async {
        eprint!("Enter PIN shown on device: ");
        let mut pin = String::new();
        let _ = std::io::stdin().read_line(&mut pin);
        pin.trim().to_string()
    })
    .await?;

    if let Some(parent) = std::path::Path::new(pairing_file_path).parent() {
        if !parent.as_os_str().is_empty() {
            let _ = tokio::fs::create_dir_all(parent).await;
        }
    }
    pairing_file.write_to_file(pairing_file_path).await?;

    let tunnel_port = rp.create_tcp_listener().await?;
    let tunnel_addr = format!("{host}:{tunnel_port}");
    let tunnel_stream = tokio::net::TcpStream::connect(&tunnel_addr).await?;
    let cd_tunnel = connect_tls_psk_tunnel_native(tunnel_stream, rp.encryption_key()).await?;

    let our_ip = cd_tunnel
        .info
        .client_address
        .parse::<std::net::IpAddr>()
        .map_err(|e| IdtError::Internal(format!("invalid client_address: {e}")))?;
    let their_ip = cd_tunnel
        .info
        .server_address
        .parse::<std::net::IpAddr>()
        .map_err(|e| IdtError::Internal(format!("invalid server_address: {e}")))?;
    let rsd_port = cd_tunnel.info.server_rsd_port;
    let mtu = cd_tunnel.info.mtu as usize;
    let inner: Box<dyn idevice::ReadWrite> = Box::new(cd_tunnel.into_inner());
    let mut raw_adapter = idevice::tcp::adapter::Adapter::new(Box::new(inner), our_ip, their_ip);
    raw_adapter.set_mss(mtu.saturating_sub(60));
    let mut adapter = raw_adapter.to_async_handle();
    let rsd_stream = adapter.connect_to_service_port(rsd_port).await?;
    let handshake = RsdHandshake::new(rsd_stream).await?;

    Ok(RsdTunnel {
        adapter,
        handshake,
        rsd_port,
    })
}

#[derive(Debug, Clone, Serialize)]
pub struct MountedImage {
    pub image_type: Option<String>,
    pub mount_path: Option<String>,
    pub raw: serde_json::Value,
}

/// Lists currently mounted disk images on the device via mobile_image_mounter.
pub async fn ddi_list(udid: Option<&str>) -> IdtResult<Vec<MountedImage>> {
    let (provider, _) = provider_for(udid).await?;
    let mut mounter = ImageMounter::connect(&provider).await?;
    let entries = mounter.copy_devices().await?;
    let mut out = Vec::with_capacity(entries.len());
    for entry in entries {
        let dict = entry.as_dictionary();
        let image_type = dict
            .and_then(|d| d.get("ImageType"))
            .and_then(|v| v.as_string())
            .map(str::to_string);
        let mount_path = dict
            .and_then(|d| d.get("MountPath"))
            .and_then(|v| v.as_string())
            .map(str::to_string);
        let raw = serde_json::to_value(&entry).unwrap_or(serde_json::Value::Null);
        out.push(MountedImage {
            image_type,
            mount_path,
            raw,
        });
    }
    Ok(out)
}

/// Mounts a classic Developer Disk Image (iOS <= 16) from local .dmg and .dmg.signature files.
pub async fn ddi_mount_developer(
    udid: Option<&str>,
    dmg_path: &str,
    sig_path: &str,
) -> IdtResult<()> {
    let image = tokio::fs::read(dmg_path).await?;
    let signature = tokio::fs::read(sig_path).await?;
    let (provider, _) = provider_for(udid).await?;
    let mut mounter = ImageMounter::connect(&provider).await?;
    mounter.mount_developer(&image, signature).await?;
    Ok(())
}

/// Mounts a Personalized Developer Disk Image (iOS 17+) using Apple TSS signing.
pub async fn ddi_mount_personalized(
    udid: Option<&str>,
    dmg_path: &str,
    trustcache_path: &str,
    manifest_path: &str,
) -> IdtResult<()> {
    let image = tokio::fs::read(dmg_path).await?;
    let trust_cache = tokio::fs::read(trustcache_path).await?;
    let build_manifest = tokio::fs::read(manifest_path).await?;

    let (provider, _) = provider_for(udid).await?;
    let mut lc = LockdownClient::connect(&provider).await?;
    let ecid = lc
        .get_value(Some("UniqueChipID"), None)
        .await?
        .as_unsigned_integer()
        .ok_or_else(|| IdtError::Internal("missing UniqueChipID from lockdown".into()))?;

    let mut mounter = ImageMounter::connect(&provider).await?;
    mounter
        .mount_personalized(&provider, image, trust_cache, &build_manifest, None, ecid)
        .await?;
    Ok(())
}

/// Unmounts a mounted image at the given mount path (default: /Developer).
pub async fn ddi_unmount(udid: Option<&str>, mount_path: &str) -> IdtResult<()> {
    let (provider, _) = provider_for(udid).await?;
    let mut mounter = ImageMounter::connect(&provider).await?;
    mounter.unmount_image(mount_path).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_rsd_ipv4_default_port() {
        let u = parse_rsd_uri("rsd://192.168.2.32?pairing=/tmp/rp.plist")
            .unwrap()
            .unwrap();
        assert_eq!(u.host, "192.168.2.32");
        assert_eq!(u.port, DEFAULT_REMOTE_PAIRING_PORT);
        assert_eq!(u.pairing_file, "/tmp/rp.plist");
        assert_eq!(u.hostname, DEFAULT_REMOTE_HOSTNAME);
    }

    #[test]
    fn parses_rsd_custom_port_and_hostname() {
        let u = parse_rsd_uri("rsd://100.64.0.9:51234?pairing=/tmp/a%20b.plist&hostname=myhost")
            .unwrap()
            .unwrap();
        assert_eq!(u.host, "100.64.0.9");
        assert_eq!(u.port, 51234);
        assert_eq!(u.pairing_file, "/tmp/a b.plist");
        assert_eq!(u.hostname, "myhost");
    }

    #[test]
    fn parses_rsd_ipv6() {
        let u = parse_rsd_uri("rsd://[fd7a:115c:a1e0::1]:49152?pairing=/tmp/rp.plist")
            .unwrap()
            .unwrap();
        assert_eq!(u.host, "fd7a:115c:a1e0::1");
        assert_eq!(u.port, 49152);
    }

    #[test]
    fn non_rsd_udid_returns_none() {
        assert!(parse_rsd_uri("00008130-0011223344556677").unwrap().is_none());
    }
}
