use idevice::debug_proxy::{DebugProxyClient, DebugserverCommand};
use idevice::dvt::process_control::ProcessControlClient;
use idevice::dvt::remote_server::RemoteServerClient;
use idevice::ReadWrite;
use serde::Serialize;

use crate::error::{IdtError, IdtResult};
use crate::tunnel::{open_rsd_tunnel_for, RsdTarget};

#[derive(Debug, Clone, Serialize)]
pub struct JitResult {
    pub pid: u64,
    pub bundle_id: Option<String>,
    pub attach_response: Option<String>,
    pub detach_response: Option<String>,
}

async fn attach_and_detach(
    debug: &mut DebugProxyClient<Box<dyn ReadWrite>>,
    pid: u64,
) -> IdtResult<(Option<String>, Option<String>)> {
    let _ = debug
        .send_command(DebugserverCommand::new("QStartNoAckMode".into(), vec![]))
        .await;
    debug.noack_mode = true;

    let attach_cmd = DebugserverCommand::new(format!("vAttach;{pid:x}"), vec![]);
    let attach_resp = debug.send_command(attach_cmd).await?;
    if let Some(ref r) = attach_resp {
        if r.starts_with('E') {
            return Err(IdtError::Internal(format!(
                "debugserver vAttach failed for pid {pid}: {r}"
            )));
        }
    }

    // Detaching leaves CS_DEBUGGED active so JIT remains enabled without holding the debugger.
    let detach_cmd = DebugserverCommand::new("D".into(), vec![]);
    let detach_resp = debug.send_command(detach_cmd).await?;
    Ok((attach_resp, detach_resp))
}

/// Launches an app suspended via DVT ProcessControl, attaches debugproxy, and detaches to enable JIT.
/// Requires Developer Mode enabled and DDI mounted on iOS 17+.
pub async fn jit_enable_app(udid: Option<&str>, bundle_id: &str) -> IdtResult<JitResult> {
    jit_enable_app_on(RsdTarget::Usb(udid), bundle_id).await
}

/// Same as `jit_enable_app`, over an explicit USB or wireless `RsdTarget`.
pub async fn jit_enable_app_on(target: RsdTarget<'_>, bundle_id: &str) -> IdtResult<JitResult> {
    let mut tunnel = open_rsd_tunnel_for(target).await?;
    let mut dvt: RemoteServerClient<Box<dyn ReadWrite>> = tunnel.connect().await?;
    dvt.read_message(0).await?;

    let mut pc = ProcessControlClient::new(&mut dvt).await?;
    let pid = pc
        .launch_app(bundle_id, None, None, true, false)
        .await?;
    drop(pc);
    drop(dvt);

    let mut debug: DebugProxyClient<Box<dyn ReadWrite>> = tunnel.connect().await?;
    let (attach_response, detach_response) = attach_and_detach(&mut debug, pid).await?;
    Ok(JitResult {
        pid,
        bundle_id: Some(bundle_id.to_string()),
        attach_response,
        detach_response,
    })
}

/// Attaches debugproxy to an already running PID and immediately detaches to enable JIT.
pub async fn jit_enable_pid(udid: Option<&str>, pid: u64) -> IdtResult<JitResult> {
    jit_enable_pid_on(RsdTarget::Usb(udid), pid).await
}

/// Same as `jit_enable_pid`, over an explicit USB or wireless `RsdTarget`.
pub async fn jit_enable_pid_on(target: RsdTarget<'_>, pid: u64) -> IdtResult<JitResult> {
    let mut tunnel = open_rsd_tunnel_for(target).await?;
    let mut debug: DebugProxyClient<Box<dyn ReadWrite>> = tunnel.connect().await?;
    let (attach_response, detach_response) = attach_and_detach(&mut debug, pid).await?;
    Ok(JitResult {
        pid,
        bundle_id: None,
        attach_response,
        detach_response,
    })
}
