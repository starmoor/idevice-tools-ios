use idevice::core_device::display_stream::DisplayServiceClient;
use idevice::core_device::hid::UniversalHidServiceClient;
use idevice::core_device::{PasteboardServiceClient, GENERAL_PASTEBOARD};
use idevice::ReadWrite;
use serde::Serialize;

use crate::error::IdtResult;
use crate::tunnel::open_rsd_tunnel;

#[derive(Debug, Clone, Serialize)]
pub struct PasteboardText {
    pub text: Option<String>,
}

/// Reads plain text from the target device's general pasteboard over CoreDevice RSD.
pub async fn pasteboard_get_text(udid: Option<&str>) -> IdtResult<PasteboardText> {
    let mut tunnel = open_rsd_tunnel(udid).await?;
    let mut pb: PasteboardServiceClient<Box<dyn ReadWrite>> = tunnel.connect().await?;
    let snap = pb.get(GENERAL_PASTEBOARD).await?;
    Ok(PasteboardText { text: snap.text() })
}

/// Sets plain text on the target device's general pasteboard over CoreDevice RSD.
pub async fn pasteboard_set_text(udid: Option<&str>, text: &str) -> IdtResult<()> {
    let mut tunnel = open_rsd_tunnel(udid).await?;
    let mut pb: PasteboardServiceClient<Box<dyn ReadWrite>> = tunnel.connect().await?;
    pb.set_text(GENERAL_PASTEBOARD, text).await?;
    Ok(())
}

/// Queries CoreDevice displayservice media support info (codecs, resolution, audio, etc.).
pub async fn display_support_info(udid: Option<&str>) -> IdtResult<serde_json::Value> {
    let mut tunnel = open_rsd_tunnel(udid).await?;
    let mut disp: DisplayServiceClient<Box<dyn ReadWrite>> = tunnel.connect().await?;
    let val = disp.get_media_support_info().await?;
    Ok(serde_json::to_value(&val).unwrap_or(serde_json::Value::Null))
}

/// Queries current CoreDevice displayservice media stream server status.
pub async fn display_status(udid: Option<&str>) -> IdtResult<serde_json::Value> {
    let mut tunnel = open_rsd_tunnel(udid).await?;
    let mut disp: DisplayServiceClient<Box<dyn ReadWrite>> = tunnel.connect().await?;
    let val = disp.get_media_stream_server_status().await?;
    Ok(serde_json::to_value(&val).unwrap_or(serde_json::Value::Null))
}

/// Stops any active CoreDevice displayservice media stream.
pub async fn display_stop(udid: Option<&str>) -> IdtResult<()> {
    let mut tunnel = open_rsd_tunnel(udid).await?;
    let mut disp: DisplayServiceClient<Box<dyn ReadWrite>> = tunnel.connect().await?;
    let _ = disp.stop_media_stream().await?;
    Ok(())
}

/// Sends a synthetic tap at normalized/pixel coordinates via UniversalHIDService.
/// Note: iOS dtuhidd requires an active displayservice media stream to accept HID events.
pub async fn hid_tap(udid: Option<&str>, x: u16, y: u16) -> IdtResult<()> {
    let mut tunnel = open_rsd_tunnel(udid).await?;
    let mut hid: UniversalHidServiceClient<Box<dyn ReadWrite>> = tunnel.connect().await?;
    hid.tap(x, y).await?;
    Ok(())
}

/// Sends a synthetic drag gesture via UniversalHIDService.
pub async fn hid_drag(
    udid: Option<&str>,
    x1: u16,
    y1: u16,
    x2: u16,
    y2: u16,
    steps: u32,
    duration_ms: u64,
) -> IdtResult<()> {
    let mut tunnel = open_rsd_tunnel(udid).await?;
    let mut hid: UniversalHidServiceClient<Box<dyn ReadWrite>> = tunnel.connect().await?;
    hid.drag(x1, y1, x2, y2, steps.max(1), duration_ms).await?;
    Ok(())
}
