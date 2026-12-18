use idevice::dvt::remote_server::RemoteServerClient;
use idevice::dvt::screenshot::ScreenshotClient as DvtScreenshotClient;
use idevice::lockdown::LockdownClient;
use idevice::screenshotr::ScreenshotService;
use idevice::{IdeviceService, ReadWrite};

use crate::conn::provider_for;
use crate::error::IdtResult;
use crate::tunnel::open_rsd_tunnel;

async fn is_ios_17_or_newer(udid: Option<&str>) -> bool {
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
    let bytes = if is_ios_17_or_newer(udid).await {
        let mut tunnel = open_rsd_tunnel(udid).await?;
        let mut dvt: RemoteServerClient<Box<dyn ReadWrite>> = tunnel.connect().await?;
        dvt.read_message(0).await?;
        let mut sc = DvtScreenshotClient::new(&mut dvt).await?;
        sc.take_screenshot().await?
    } else {
        let (provider, _) = provider_for(udid).await?;
        let mut sc = ScreenshotService::connect(&provider).await?;
        sc.take_screenshot().await?
    };

    tokio::fs::write(output_path, &bytes).await?;
    Ok(bytes.len())
}
