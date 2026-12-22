use idevice::dvt::remote_server::RemoteServerClient;
use idevice::dvt::screenshot::ScreenshotClient as DvtScreenshotClient;
use idevice::lockdown::LockdownClient;
use idevice::screenshotr::ScreenshotService;
use idevice::{IdeviceService, ReadWrite};

use crate::conn::provider_for;
use crate::error::IdtResult;
use crate::tunnel::{open_rsd_tunnel_for, RsdTarget};

async fn is_ios_17_or_newer(udid: Option<&str>) -> bool {
    if let Some(raw) = udid {
        if raw.starts_with("rsd://") {
            return true;
        }
    }
    if let Ok((provider, _)) = provider_for(udid).await {
        if let Ok(mut lc) = LockdownClient::connect(&provider).await {
            if let Ok(v) = lc.get_value(Some("ProductVersion"), None).await {
                if let Some(ver) = v.as_string() {
                    if let Some(major) = ver.split('.').next().and_then(|s| s.parse::<u32>().ok()) {
                        return major >= 17;
                    }
                }
            }
        }
    }
    false
}

/// Captures a lossless screenshot and writes it to `output_path`.
/// Uses DVT ScreenshotClient over RSD on iOS 17+, and screenshotr over lockdownd on iOS <= 16.
pub async fn save_screenshot(udid: Option<&str>, output_path: &str) -> IdtResult<usize> {
    save_screenshot_on(RsdTarget::Usb(udid), output_path).await
}

/// Same as `save_screenshot`, over an explicit USB or wireless `RsdTarget`.
/// Wireless targets always use DVT `ScreenshotClient` over RSD (iOS 17+).
pub async fn save_screenshot_on(target: RsdTarget<'_>, output_path: &str) -> IdtResult<usize> {
    let use_rsd = match target {
        RsdTarget::Remote(_) => true,
        RsdTarget::Usb(udid) => is_ios_17_or_newer(udid).await,
    };
    let bytes = if use_rsd {
        let mut tunnel = open_rsd_tunnel_for(target).await?;
        let mut dvt: RemoteServerClient<Box<dyn ReadWrite>> = tunnel.connect().await?;
        dvt.read_message(0).await?;
        let mut sc = DvtScreenshotClient::new(&mut dvt).await?;
        sc.take_screenshot().await?
    } else if let RsdTarget::Usb(udid) = target {
        let (provider, _) = provider_for(udid).await?;
        let mut sc = ScreenshotService::connect(&provider).await?;
        sc.take_screenshot().await?
    } else {
        unreachable!()
    };

    tokio::fs::write(output_path, &bytes).await?;
    Ok(bytes.len())
}
