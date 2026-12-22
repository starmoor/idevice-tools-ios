use idevice::dvt::device_info::DeviceInfoClient;
use idevice::dvt::process_control::ProcessControlClient;
use idevice::dvt::remote_server::RemoteServerClient;
use idevice::dvt::sysmontap::{SysmontapClient, SysmontapConfig};
use idevice::ReadWrite;
use serde::Serialize;

use crate::error::IdtResult;
use crate::tunnel::{open_rsd_tunnel_for, RsdTarget};

#[derive(Debug, Clone, Serialize)]
pub struct ProcessEntry {
    pub pid: u32,
    pub name: String,
    pub real_app_name: String,
    pub is_application: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct LaunchResult {
    pub pid: u64,
    pub bundle_id: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SysmonSnapshot {
    pub system_cpu_usage: Option<serde_json::Value>,
    pub system: Option<serde_json::Value>,
    pub processes: Option<serde_json::Value>,
}

/// Lists running processes on the target device via DVT DeviceInfo over RSD.
pub async fn ps_list(udid: Option<&str>) -> IdtResult<Vec<ProcessEntry>> {
    ps_list_on(RsdTarget::Usb(udid)).await
}

/// Same as `ps_list`, over an explicit USB or wireless `RsdTarget`.
pub async fn ps_list_on(target: RsdTarget<'_>) -> IdtResult<Vec<ProcessEntry>> {
    let mut tunnel = open_rsd_tunnel_for(target).await?;
    let mut dvt: RemoteServerClient<Box<dyn ReadWrite>> = tunnel.connect().await?;
    dvt.read_message(0).await?;
    let mut info = DeviceInfoClient::new(&mut dvt).await?;
    let procs = info.running_processes().await?;
    Ok(procs
        .into_iter()
        .map(|p| ProcessEntry {
            pid: p.pid,
            name: p.name,
            real_app_name: p.real_app_name,
            is_application: p.is_application,
        })
        .collect())
}

/// Launches an app by bundle ID via DVT ProcessControl over RSD.
pub async fn ps_launch(
    udid: Option<&str>,
    bundle_id: &str,
    kill_existing: bool,
) -> IdtResult<LaunchResult> {
    ps_launch_on(RsdTarget::Usb(udid), bundle_id, kill_existing).await
}

/// Same as `ps_launch`, over an explicit USB or wireless `RsdTarget`.
pub async fn ps_launch_on(
    target: RsdTarget<'_>,
    bundle_id: &str,
    kill_existing: bool,
) -> IdtResult<LaunchResult> {
    let mut tunnel = open_rsd_tunnel_for(target).await?;
    let mut dvt: RemoteServerClient<Box<dyn ReadWrite>> = tunnel.connect().await?;
    dvt.read_message(0).await?;
    let mut pc = ProcessControlClient::new(&mut dvt).await?;
    let pid = pc
        .launch_app(bundle_id, None, None, false, kill_existing)
        .await?;
    Ok(LaunchResult {
        pid,
        bundle_id: bundle_id.to_string(),
    })
}

/// Kills a running process by PID via DVT ProcessControl over RSD.
pub async fn ps_kill(udid: Option<&str>, pid: u64) -> IdtResult<()> {
    ps_kill_on(RsdTarget::Usb(udid), pid).await
}

/// Same as `ps_kill`, over an explicit USB or wireless `RsdTarget`.
pub async fn ps_kill_on(target: RsdTarget<'_>, pid: u64) -> IdtResult<()> {
    let mut tunnel = open_rsd_tunnel_for(target).await?;
    let mut dvt: RemoteServerClient<Box<dyn ReadWrite>> = tunnel.connect().await?;
    dvt.read_message(0).await?;
    let mut pc = ProcessControlClient::new(&mut dvt).await?;
    pc.kill_app(pid).await?;
    Ok(())
}

/// Collects `count` sysmontap CPU/memory/process samples via DVT over RSD.
pub async fn sysmon_sample(
    udid: Option<&str>,
    interval_ms: u32,
    count: usize,
) -> IdtResult<Vec<SysmonSnapshot>> {
    sysmon_sample_on(RsdTarget::Usb(udid), interval_ms, count).await
}

/// Same as `sysmon_sample`, over an explicit USB or wireless `RsdTarget`.
pub async fn sysmon_sample_on(
    target: RsdTarget<'_>,
    interval_ms: u32,
    count: usize,
) -> IdtResult<Vec<SysmonSnapshot>> {
    let mut tunnel = open_rsd_tunnel_for(target).await?;
    let mut dvt: RemoteServerClient<Box<dyn ReadWrite>> = tunnel.connect().await?;
    dvt.read_message(0).await?;

    let mut info = DeviceInfoClient::new(&mut dvt).await?;
    let proc_attrs = info.sysmon_process_attributes().await.unwrap_or_default();
    let sys_attrs = info.sysmon_system_attributes().await.unwrap_or_default();
    drop(info);

    let mut tap = SysmontapClient::new(&mut dvt).await?;
    let cfg = SysmontapConfig {
        interval_ms: interval_ms.max(100),
        process_attributes: proc_attrs,
        system_attributes: sys_attrs,
    };
    tap.set_config(&cfg).await?;
    tap.start().await?;

    let n = count.max(1);
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        let sample = tap.next_sample().await?;
        out.push(SysmonSnapshot {
            system_cpu_usage: sample
                .system_cpu_usage
                .and_then(|d| serde_json::to_value(d).ok()),
            system: sample.system.and_then(|v| serde_json::to_value(v).ok()),
            processes: sample.processes.and_then(|d| serde_json::to_value(d).ok()),
        });
    }
    let _ = tap.stop().await;
    Ok(out)
}
