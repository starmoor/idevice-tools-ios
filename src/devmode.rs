use idevice::amfi::AmfiClient;
use idevice::IdeviceService;
use serde::Serialize;

use crate::conn::provider_for;
use crate::error::IdtResult;

#[derive(Debug, Clone, Serialize)]
pub struct DevModeStatus {
    pub enabled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DevModeAction {
    Reveal,
    Enable,
    Accept,
}

pub async fn devmode_status(udid: Option<&str>) -> IdtResult<DevModeStatus> {
    let (provider, _) = provider_for(udid).await?;
    let mut amfi = AmfiClient::connect(&provider).await?;
    let enabled = amfi.get_developer_mode_status().await?;
    Ok(DevModeStatus { enabled })
}

pub async fn run_devmode_action(udid: Option<&str>, action: DevModeAction) -> IdtResult<()> {
    let (provider, _) = provider_for(udid).await?;
    let mut amfi = AmfiClient::connect(&provider).await?;
    match action {
        DevModeAction::Reveal => amfi.reveal_developer_mode_option_in_ui().await?,
        DevModeAction::Enable => amfi.enable_developer_mode().await?,
        DevModeAction::Accept => amfi.accept_developer_mode().await?,
    }
    Ok(())
}
