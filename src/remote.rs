use idevice::core_device::display_stream::{
    build_keyframe_request, build_liveness, build_screen_audio_offer, build_screen_video_offer,
    build_start_audio_parameters, build_start_video_parameters, is_rtcp, CallInfoBlob,
    DisplayServiceClient, HevcDepacketizer, RtpPacket,
};
use idevice::core_device::hid::UniversalHidServiceClient;
use idevice::core_device::{PasteboardServiceClient, GENERAL_PASTEBOARD};
use idevice::ReadWrite;
use serde::Serialize;
use std::time::{Duration, Instant};

use crate::error::IdtResult;
use crate::tunnel::{
    open_rsd_tunnel_for, open_rsd_tunnel_remote, RsdTarget, RsdTunnel, DEFAULT_REMOTE_HOSTNAME,
};

#[derive(Debug, Clone, Serialize)]
pub struct PasteboardText {
    pub text: Option<String>,
}

/// Reads plain text from the target device's general pasteboard over CoreDevice RSD.
pub async fn pasteboard_get_text(udid: Option<&str>) -> IdtResult<PasteboardText> {
    pasteboard_get_text_on(RsdTarget::Usb(udid)).await
}

/// Same as `pasteboard_get_text`, over an explicit USB or wireless `RsdTarget`.
pub async fn pasteboard_get_text_on(target: RsdTarget<'_>) -> IdtResult<PasteboardText> {
    let mut tunnel = open_rsd_tunnel_for(target).await?;
    let mut pb: PasteboardServiceClient<Box<dyn ReadWrite>> = tunnel.connect().await?;
    let snap = pb.get(GENERAL_PASTEBOARD).await?;
    Ok(PasteboardText { text: snap.text() })
}

/// Sets plain text on the target device's general pasteboard over CoreDevice RSD.
pub async fn pasteboard_set_text(udid: Option<&str>, text: &str) -> IdtResult<()> {
    pasteboard_set_text_on(RsdTarget::Usb(udid), text).await
}

/// Same as `pasteboard_set_text`, over an explicit USB or wireless `RsdTarget`.
pub async fn pasteboard_set_text_on(target: RsdTarget<'_>, text: &str) -> IdtResult<()> {
    let mut tunnel = open_rsd_tunnel_for(target).await?;
    let mut pb: PasteboardServiceClient<Box<dyn ReadWrite>> = tunnel.connect().await?;
    pb.set_text(GENERAL_PASTEBOARD, text).await?;
    Ok(())
}

/// Queries CoreDevice displayservice media support info (codecs, resolution, audio, etc.).
pub async fn display_support_info(udid: Option<&str>) -> IdtResult<serde_json::Value> {
    display_support_info_on(RsdTarget::Usb(udid)).await
}

/// Same as `display_support_info`, over an explicit USB or wireless `RsdTarget`.
pub async fn display_support_info_on(target: RsdTarget<'_>) -> IdtResult<serde_json::Value> {
    let mut tunnel = open_rsd_tunnel_for(target).await?;
    let mut disp: DisplayServiceClient<Box<dyn ReadWrite>> = tunnel.connect().await?;
    let val = disp.get_media_support_info().await?;
    Ok(serde_json::to_value(&val).unwrap_or(serde_json::Value::Null))
}

/// Queries current CoreDevice displayservice media stream server status.
pub async fn display_status(udid: Option<&str>) -> IdtResult<serde_json::Value> {
    display_status_on(RsdTarget::Usb(udid)).await
}

/// Same as `display_status`, over an explicit USB or wireless `RsdTarget`.
pub async fn display_status_on(target: RsdTarget<'_>) -> IdtResult<serde_json::Value> {
    let mut tunnel = open_rsd_tunnel_for(target).await?;
    let mut disp: DisplayServiceClient<Box<dyn ReadWrite>> = tunnel.connect().await?;
    let val = disp.get_media_stream_server_status().await?;
    Ok(serde_json::to_value(&val).unwrap_or(serde_json::Value::Null))
}

/// Stops any active CoreDevice displayservice media stream.
pub async fn display_stop(udid: Option<&str>) -> IdtResult<()> {
    display_stop_on(RsdTarget::Usb(udid)).await
}

/// Same as `display_stop`, over an explicit USB or wireless `RsdTarget`.
pub async fn display_stop_on(target: RsdTarget<'_>) -> IdtResult<()> {
    let mut tunnel = open_rsd_tunnel_for(target).await?;
    let mut disp: DisplayServiceClient<Box<dyn ReadWrite>> = tunnel.connect().await?;
    let _ = disp.stop_media_stream().await?;
    Ok(())
}

/// Sends a synthetic tap at normalized/pixel coordinates via UniversalHIDService.
/// Note: iOS dtuhidd requires an active displayservice media stream to accept HID events.
pub async fn hid_tap(udid: Option<&str>, x: u16, y: u16) -> IdtResult<()> {
    hid_tap_on(RsdTarget::Usb(udid), x, y).await
}

/// Same as `hid_tap`, over an explicit USB or wireless `RsdTarget`.
pub async fn hid_tap_on(target: RsdTarget<'_>, x: u16, y: u16) -> IdtResult<()> {
    let mut tunnel = open_rsd_tunnel_for(target).await?;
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
    hid_drag_on(RsdTarget::Usb(udid), x1, y1, x2, y2, steps, duration_ms).await
}

/// Same as `hid_drag`, over an explicit USB or wireless `RsdTarget`.
pub async fn hid_drag_on(
    target: RsdTarget<'_>,
    x1: u16,
    y1: u16,
    x2: u16,
    y2: u16,
    steps: u32,
    duration_ms: u64,
) -> IdtResult<()> {
    let mut tunnel = open_rsd_tunnel_for(target).await?;
    let mut hid: UniversalHidServiceClient<Box<dyn ReadWrite>> = tunnel.connect().await?;
    hid.drag(x1, y1, x2, y2, steps.max(1), duration_ms).await?;
    Ok(())
}

#[derive(Debug, Clone, Serialize)]
pub struct DisplayStreamStats {
    pub rtp_packets: u64,
    pub rtcp_packets: u64,
    pub hevc_chunks: u64,
    pub hevc_bytes: u64,
    pub has_parameter_sets: bool,
}

/// Streams Annex-B HEVC video from the target device over USB CoreDevice `displayservice`.
/// Invokes `on_chunk` for each reassembled Annex-B HEVC chunk; return `false` to stop.
pub async fn display_stream_hevc<F>(
    udid: Option<&str>,
    display_id: i64,
    max_duration: Option<Duration>,
    on_chunk: F,
) -> IdtResult<DisplayStreamStats>
where
    F: FnMut(&[u8]) -> bool,
{
    let tunnel = open_rsd_tunnel_for(RsdTarget::Usb(udid)).await?;
    display_stream_hevc_over_tunnel(tunnel, display_id, max_duration, on_chunk).await
}

/// Streams Annex-B HEVC video over TCP/IP (Wi-Fi LAN or Tailscale) using `remote_pairing`.
pub async fn display_stream_hevc_remote<F>(
    host: &str,
    port: u16,
    pairing_file: &str,
    display_id: i64,
    max_duration: Option<Duration>,
    on_chunk: F,
) -> IdtResult<DisplayStreamStats>
where
    F: FnMut(&[u8]) -> bool,
{
    let tunnel = open_rsd_tunnel_remote(host, port, pairing_file, DEFAULT_REMOTE_HOSTNAME).await?;
    display_stream_hevc_over_tunnel(tunnel, display_id, max_duration, on_chunk).await
}

pub async fn display_stream_hevc_over_tunnel<F>(
    mut tunnel: RsdTunnel,
    display_id: i64,
    max_duration: Option<Duration>,
    mut on_chunk: F,
) -> IdtResult<DisplayStreamStats>
where
    F: FnMut(&[u8]) -> bool,
{
    let mut disp: DisplayServiceClient<Box<dyn ReadWrite>> = tunnel.connect().await?;

    let support = disp.get_media_support_info().await?;
    let fw_ver = support
        .as_dictionary()
        .and_then(|d| d.get("avcFrameworkVersion"))
        .and_then(|v| v.as_string())
        .unwrap_or("2260.15.1")
        .to_string();
    let features = support
        .as_dictionary()
        .and_then(|d| d.get("supportedFeatures"))
        .and_then(|v| v.as_unsigned_integer())
        .unwrap_or(972);

    let audio_udp = tunnel.adapter.bind_udp(0).await?;
    let video_udp = tunnel.adapter.bind_udp(0).await?;
    let host_ip = tunnel.adapter.host_ip().to_string();
    let peer_ip = tunnel.adapter.peer_ip().to_string();

    let session_id = uuid::Uuid::new_v4();
    let video_ssrc = (uuid::Uuid::new_v4().as_u128() as u32) | 1;
    let call_id_num: u32 = 123456;
    let call_id_str = call_id_num.to_string();
    let call_info = CallInfoBlob {
        call_id: call_id_num,
        client_version: 2,
        device_type: "Mac15,6".into(),
        framework_version: fw_ver,
        os_version: "15.0".into(),
        device_name: Some("iMirror".into()),
        audio_device_uid: None,
    };

    // Device Hub establishes the screen-sharing session by starting audio first.
    let audio_offer = build_screen_audio_offer(&call_id_str, &call_info)?;
    let audio_params = build_start_audio_parameters(
        &host_ip,
        audio_udp.local_port(),
        &peer_ip,
        0,
        audio_offer,
        features,
        session_id,
    );
    let _ = disp.start_media_stream(audio_params).await;

    let video_offer = build_screen_video_offer(&call_id_str, &call_info, video_ssrc)?;
    let video_params = build_start_video_parameters(
        &host_ip,
        video_udp.local_port(),
        &peer_ip,
        0,
        video_offer,
        features,
        display_id,
        session_id,
    );
    let video_resp = disp.start_media_stream(video_params).await?;

    let mut remote_port: Option<u16> = video_resp
        .as_dictionary()
        .and_then(|d| d.get("senderPort").or_else(|| d.get("remotePort")))
        .and_then(|v| v.as_unsigned_integer())
        .map(|p| p as u16)
        .filter(|&p| p != 0);

    let mut depacketizer = HevcDepacketizer::new();
    let mut stats = DisplayStreamStats {
        rtp_packets: 0,
        rtcp_packets: 0,
        hevc_chunks: 0,
        hevc_bytes: 0,
        has_parameter_sets: false,
    };
    let mut media_ssrc: u32 = 0;
    let mut fir_seq: u8 = 0;
    let start = Instant::now();
    let mut last_rtcp = Instant::now() - Duration::from_secs(2);

    loop {
        if let Some(limit) = max_duration {
            if start.elapsed() >= limit {
                break;
            }
        }

        let wait_ms = if let Some(limit) = max_duration {
            limit
                .saturating_sub(start.elapsed())
                .min(Duration::from_millis(250))
        } else {
            Duration::from_millis(250)
        };

        match tokio::time::timeout(wait_ms, video_udp.recv()).await {
            Ok(Ok(dg)) => {
                if remote_port.is_none() && dg.source_port != 0 {
                    remote_port = Some(dg.source_port);
                }
                if is_rtcp(&dg.data) {
                    stats.rtcp_packets += 1;
                } else if let Some(pkt) = RtpPacket::parse(&dg.data) {
                    stats.rtp_packets += 1;
                    if media_ssrc == 0 {
                        media_ssrc = pkt.ssrc;
                    }
                    depacketizer.push(pkt.sequence_number, pkt.timestamp, pkt.payload);
                    let chunk = depacketizer.take_output();
                    if !chunk.is_empty() {
                        stats.hevc_chunks += 1;
                        stats.hevc_bytes += chunk.len() as u64;
                        stats.has_parameter_sets = depacketizer.has_parameter_sets();
                        if !on_chunk(&chunk) {
                            break;
                        }
                    }
                }
            }
            Ok(Err(_)) => break,
            Err(_) => {}
        }

        if last_rtcp.elapsed() >= Duration::from_millis(500) {
            if let Some(port) = remote_port {
                let liveness = build_liveness(video_ssrc, "iMirror", &[]);
                let _ = video_udp.send_to(port, liveness).await;
                if !depacketizer.has_parameter_sets() && media_ssrc != 0 {
                    fir_seq = fir_seq.wrapping_add(1);
                    let kf = build_keyframe_request(video_ssrc, "iMirror", media_ssrc, &[], fir_seq);
                    let _ = video_udp.send_to(port, kf).await;
                }
            }
            last_rtcp = Instant::now();
        }
    }

    let _ = disp.stop_media_stream().await;
    Ok(stats)
}
