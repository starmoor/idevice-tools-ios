use idevice::afc::opcode::AfcFopenMode;
use idevice::crashreportcopymobile::{flush_reports, CrashReportCopyMobileClient};
use idevice::IdeviceService;
use std::path::Path;
use tokio::io::AsyncWriteExt;

use crate::conn::provider_for;
use crate::error::AptResult;
use crate::fs::{join_remote, FsEntry};

const CRASH_CHUNK_BYTES: usize = 256 * 1024;

/// Trigger `com.apple.crashreportmover` so pending crash logs are flushed into the AFC directory.
pub async fn crash_flush(udid: Option<&str>) -> AptResult<()> {
    let (provider, _) = provider_for(udid).await?;
    flush_reports(&provider).await?;
    Ok(())
}

/// List crash report entries in the given directory (defaults to `/`).
pub async fn crash_ls(udid: Option<&str>, dir_path: Option<&str>) -> AptResult<Vec<FsEntry>> {
    let (provider, _) = provider_for(udid).await?;
    let mut client = CrashReportCopyMobileClient::connect(&provider).await?;
    let dir = dir_path.unwrap_or("/");
    let names = client.afc_client.list_dir(dir).await?;
    let mut entries = Vec::new();
    for name in names {
        if name == "." || name == ".." {
            continue;
        }
        let full = join_remote(dir, &name);
        if let Ok(info) = client.afc_client.get_file_info(&full).await {
            entries.push(FsEntry {
                name,
                path: full,
                is_dir: info.st_ifmt == "S_IFDIR",
                size: info.size,
                modified: info.modified.format("%Y-%m-%d %H:%M:%S").to_string(),
                link_target: info.st_link_target,
            });
        } else {
            entries.push(FsEntry {
                name,
                path: full,
                is_dir: false,
                size: 0,
                modified: String::new(),
                link_target: None,
            });
        }
    }
    entries.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.cmp(&b.name)));
    Ok(entries)
}

/// Stream a single crash report file from the device to a local path.
pub async fn crash_pull(
    udid: Option<&str>,
    remote_path: &str,
    local_path: &str,
) -> AptResult<u64> {
    let (provider, _) = provider_for(udid).await?;
    let mut client = CrashReportCopyMobileClient::connect(&provider).await?;
    let normalized = if remote_path.starts_with('/') {
        remote_path.to_string()
    } else {
        format!("/{remote_path}")
    };
    let mut fd = client
        .afc_client
        .open(&normalized, AfcFopenMode::RdOnly)
        .await?;
    if let Some(parent) = Path::new(local_path).parent() {
        if !parent.as_os_str().is_empty() {
            tokio::fs::create_dir_all(parent).await?;
        }
    }
    let mut out = tokio::fs::File::create(local_path).await?;
    let mut total: u64 = 0;
    loop {
        let chunk = fd.read_n(CRASH_CHUNK_BYTES).await?;
        if chunk.is_empty() {
            break;
        }
        out.write_all(&chunk).await?;
        total += chunk.len() as u64;
    }
    out.flush().await?;
    let _ = fd.close().await;
    Ok(total)
}

/// Remove a crash report file (or directory if `recursive` is true).
pub async fn crash_rm(
    udid: Option<&str>,
    remote_path: &str,
    recursive: bool,
) -> AptResult<()> {
    let (provider, _) = provider_for(udid).await?;
    let mut client = CrashReportCopyMobileClient::connect(&provider).await?;
    let normalized = if remote_path.starts_with('/') {
        remote_path.to_string()
    } else {
        format!("/{remote_path}")
    };
    if recursive {
        client.afc_client.remove_all(&normalized).await?;
    } else {
        client.afc_client.remove(&normalized).await?;
    }
    Ok(())
}
