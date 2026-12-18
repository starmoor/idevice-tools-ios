use idevice::core_device_proxy::CoreDeviceProxy;
use idevice::lockdown::LockdownClient;
use idevice::mobile_image_mounter::ImageMounter;
use idevice::provider::RsdProvider;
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
