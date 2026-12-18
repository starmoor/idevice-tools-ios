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

/// Opens a pure-userspace CoreDeviceProxy TCP/IPv6 tunnel and performs the RSD handshake.
/// Works on iOS 17+ without requiring a host kernel utun interface.
pub async fn open_rsd_tunnel(udid: Option<&str>) -> IdtResult<RsdTunnel> {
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
