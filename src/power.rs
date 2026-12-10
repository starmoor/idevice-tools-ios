use idevice::diagnostics_relay::DiagnosticsRelayClient;
use idevice::lockdown::LockdownClient;
use idevice::IdeviceService;

use crate::conn::provider_for;
use crate::error::IdtResult;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerAction {
    Restart,
    Shutdown,
    Sleep,
    Recovery,
}

pub async fn run_power_action(udid: Option<&str>, action: PowerAction) -> IdtResult<()> {
    let (provider, _) = provider_for(udid).await?;
    match action {
        PowerAction::Recovery => {
            let mut lc = LockdownClient::connect(&provider).await?;
            lc.enter_recovery().await?;
            Ok(())
        }
        PowerAction::Restart | PowerAction::Shutdown | PowerAction::Sleep => {
            let mut diag = DiagnosticsRelayClient::connect(&provider).await?;
            match action {
                PowerAction::Restart => diag.restart().await?,
                PowerAction::Shutdown => diag.shutdown().await?,
                PowerAction::Sleep => diag.sleep().await?,
                PowerAction::Recovery => unreachable!(),
            }
            let _ = diag.goodbye().await;
            Ok(())
        }
    }
}
