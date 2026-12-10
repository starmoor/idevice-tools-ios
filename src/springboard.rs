use idevice::springboardservices::{InterfaceOrientation, SpringBoardServicesClient};
use idevice::IdeviceService;
use serde::Serialize;
use serde_json::Value as JsonValue;
use std::path::Path;

use crate::conn::provider_for;
use crate::error::AptResult;
use crate::inspect::plist_to_json;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WallpaperKind {
    HomeScreen,
    LockScreen,
}

#[derive(Debug, Clone, Serialize)]
pub struct OrientationInfo {
    pub code: u8,
    pub name: &'static str,
}

fn orientation_info(o: InterfaceOrientation) -> OrientationInfo {
    match o {
        InterfaceOrientation::Portrait => OrientationInfo {
            code: 1,
            name: "portrait",
        },
        InterfaceOrientation::PortraitUpsideDown => OrientationInfo {
            code: 2,
            name: "portrait_upside_down",
        },
        InterfaceOrientation::LandscapeRight => OrientationInfo {
            code: 3,
            name: "landscape_right",
        },
        InterfaceOrientation::LandscapeLeft => OrientationInfo {
            code: 4,
            name: "landscape_left",
        },
        InterfaceOrientation::Unknown => OrientationInfo {
            code: 0,
            name: "unknown",
        },
    }
}

async fn write_bytes(local_path: &str, data: &[u8]) -> AptResult<u64> {
    if let Some(parent) = Path::new(local_path).parent() {
        if !parent.as_os_str().is_empty() {
            tokio::fs::create_dir_all(parent).await?;
        }
    }
    tokio::fs::write(local_path, data).await?;
    Ok(data.len() as u64)
}

/// Fetch an installed app's PNG icon data and write it to `local_path`.
pub async fn save_app_icon_png(
    udid: Option<&str>,
    bundle_id: &str,
    local_path: &str,
) -> AptResult<u64> {
    let (provider, _) = provider_for(udid).await?;
    let mut client = SpringBoardServicesClient::connect(&provider).await?;
    let png = client.get_icon_pngdata(bundle_id.to_string()).await?;
    write_bytes(local_path, &png).await
}

/// Fetch the device's home screen or lock screen wallpaper preview PNG.
pub async fn save_wallpaper_png(
    udid: Option<&str>,
    kind: WallpaperKind,
    local_path: &str,
) -> AptResult<u64> {
    let (provider, _) = provider_for(udid).await?;
    let mut client = SpringBoardServicesClient::connect(&provider).await?;
    let png = match kind {
        WallpaperKind::HomeScreen => client.get_home_screen_wallpaper_preview_pngdata().await?,
        WallpaperKind::LockScreen => client.get_lock_screen_wallpaper_preview_pngdata().await?,
    };
    write_bytes(local_path, &png).await
}

/// Query the device's current SpringBoard interface orientation.
pub async fn get_orientation(udid: Option<&str>) -> AptResult<OrientationInfo> {
    let (provider, _) = provider_for(udid).await?;
    let mut client = SpringBoardServicesClient::connect(&provider).await?;
    let o = client.get_interface_orientation().await?;
    Ok(orientation_info(o))
}

/// Query the device's home screen icon layout as JSON.
pub async fn get_icon_state(udid: Option<&str>) -> AptResult<JsonValue> {
    let (provider, _) = provider_for(udid).await?;
    let mut client = SpringBoardServicesClient::connect(&provider).await?;
    let val = client.get_icon_state(None).await?;
    Ok(plist_to_json(&val))
}
