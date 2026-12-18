use idevice::restore::recovery::{DeviceInfo, RecoveryDevice, RecoveryTransport};
use serde::Serialize;

use crate::error::IdtResult;
use crate::power::{run_power_action, PowerAction};

#[derive(Debug, Clone, Serialize)]
pub struct RecoveryInfo {
    pub mode: String,
    pub cpid: Option<u64>,
    pub bdid: Option<u64>,
    pub ecid: Option<u64>,
    pub srtg: Option<String>,
}

impl RecoveryInfo {
    fn from_device(dev: &RecoveryDevice) -> Self {
        let info: &DeviceInfo = dev.info();
        Self {
            mode: format!("{:?}", dev.mode()),
            cpid: info.cpid,
            bdid: info.bdid,
            ecid: info.ecid,
            srtg: info.srtg.clone(),
        }
    }
}

/// Puts a normal-mode paired device into Recovery mode via lockdownd.
pub async fn enter_recovery(udid: Option<&str>) -> IdtResult<()> {
    run_power_action(udid, PowerAction::Recovery).await
}

/// Queries iBoot/DFU device info over a raw USB RecoveryTransport.
pub async fn recovery_info_with_transport(
    transport: Box<dyn RecoveryTransport>,
) -> IdtResult<RecoveryInfo> {
    let dev = RecoveryDevice::new(transport).await?;
    Ok(RecoveryInfo::from_device(&dev))
}

/// Sets auto-boot=true, saves env, and reboots a Recovery-mode device back to normal iOS.
pub async fn exit_recovery_with_transport(
    transport: Box<dyn RecoveryTransport>,
) -> IdtResult<()> {
    let mut dev = RecoveryDevice::new(transport).await?;
    dev.set_autoboot(true).await?;
    dev.send_command("saveenv").await?;
    dev.reboot().await?;
    Ok(())
}

/// Sends a raw iBoot command to a Recovery-mode device.
pub async fn recovery_command_with_transport(
    transport: Box<dyn RecoveryTransport>,
    command: &str,
) -> IdtResult<()> {
    let mut dev = RecoveryDevice::new(transport).await?;
    dev.send_command(command).await?;
    Ok(())
}
