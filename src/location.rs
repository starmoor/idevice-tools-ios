use idevice::dvt::location_simulation::LocationSimulationClient;
use idevice::dvt::remote_server::RemoteServerClient;
use idevice::lockdown::LockdownClient;
use idevice::simulate_location::LocationSimulationService;
use idevice::{IdeviceService, ReadWrite};
use serde::Serialize;

use crate::conn::provider_for;
use crate::error::IdtResult;
use crate::tunnel::open_rsd_tunnel;

#[derive(Debug, Clone, Serialize)]
pub struct LocationResult {
    pub mode: String,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
}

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

/// Sets a simulated GPS location on the target device.
/// On iOS <= 16 uses com.apple.dt.simulatelocation; on iOS 17+ uses DVT LocationSimulation over RSD.
/// Note: on iOS 17+, iOS resets the simulated location once the DVT connection drops; use
/// `hold_secs` (or Ctrl-C in CLI) to keep the tunnel alive as long as needed.
pub async fn location_set(
    udid: Option<&str>,
    latitude: f64,
    longitude: f64,
    hold_secs: Option<u64>,
) -> IdtResult<LocationResult> {
    if is_ios_17_or_newer(udid).await {
        let mut tunnel = open_rsd_tunnel(udid).await?;
        let mut dvt: RemoteServerClient<Box<dyn ReadWrite>> = tunnel.connect().await?;
        dvt.read_message(0).await?;
        let mut loc = LocationSimulationClient::new(&mut dvt).await?;
        loc.set(latitude, longitude).await?;
        if let Some(secs) = hold_secs {
            if secs > 0 {
                tokio::time::sleep(std::time::Duration::from_secs(secs)).await;
            }
        }
        Ok(LocationResult {
            mode: "rsd-dvt".into(),
            latitude: Some(latitude),
            longitude: Some(longitude),
        })
    } else {
        let (provider, _) = provider_for(udid).await?;
        let mut svc = LocationSimulationService::connect(&provider).await?;
        svc.set(&latitude.to_string(), &longitude.to_string())
            .await?;
        Ok(LocationResult {
            mode: "lockdown".into(),
            latitude: Some(latitude),
            longitude: Some(longitude),
        })
    }
}

/// Clears any simulated GPS location and restores real GPS.
pub async fn location_clear(udid: Option<&str>) -> IdtResult<LocationResult> {
    if is_ios_17_or_newer(udid).await {
        let mut tunnel = open_rsd_tunnel(udid).await?;
        let mut dvt: RemoteServerClient<Box<dyn ReadWrite>> = tunnel.connect().await?;
        dvt.read_message(0).await?;
        let mut loc = LocationSimulationClient::new(&mut dvt).await?;
        loc.clear().await?;
        Ok(LocationResult {
            mode: "rsd-dvt".into(),
            latitude: None,
            longitude: None,
        })
    } else {
        let (provider, _) = provider_for(udid).await?;
        let mut svc = LocationSimulationService::connect(&provider).await?;
        svc.clear().await?;
        Ok(LocationResult {
            mode: "lockdown".into(),
            latitude: None,
            longitude: None,
        })
    }
}
