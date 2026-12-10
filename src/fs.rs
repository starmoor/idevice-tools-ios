use idevice::afc::opcode::AfcFopenMode;
use idevice::afc::AfcClient;
use idevice::house_arrest::HouseArrestClient;
use idevice::IdeviceService;
use serde::Serialize;
use std::path::Path;
use tokio::io::AsyncWriteExt;

use crate::conn::provider_for;
use crate::error::AptResult;

#[derive(Debug, Clone, Serialize)]
pub struct FsEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub size: usize,
    pub modified: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link_target: Option<String>,
}

async fn open_afc(udid: Option<&str>, app_bundle_id: Option<&str>) -> AptResult<AfcClient> {
    let (provider, _) = provider_for(udid).await?;
    if let Some(bundle_id) = app_bundle_id {
        let ha = HouseArrestClient::connect(&provider).await?;
        let afc = ha.vend_documents(bundle_id.to_string()).await?;
        Ok(afc)
    } else {
        let afc = AfcClient::connect(&provider).await?;
        Ok(afc)
    }
}

fn join_remote(dir: &str, name: &str) -> String {
    if dir == "/" || dir.is_empty() {
        format!("/{name}")
    } else {
        format!("{}/{name}", dir.trim_end_matches('/'))
    }
}

pub async fn fs_ls(
    udid: Option<&str>,
    app_bundle_id: Option<&str>,
    remote_path: &str,
) -> AptResult<Vec<FsEntry>> {
    let mut afc = open_afc(udid, app_bundle_id).await?;
    let names = afc.list_dir(remote_path).await?;
    let mut entries = Vec::new();
    for name in names {
        if name == "." || name == ".." {
            continue;
        }
        let full = join_remote(remote_path, &name);
        if let Ok(info) = afc.get_file_info(&full).await {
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

pub async fn fs_pull(
    udid: Option<&str>,
    app_bundle_id: Option<&str>,
    remote_path: &str,
    local_path: &str,
) -> AptResult<u64> {
    let mut afc = open_afc(udid, app_bundle_id).await?;
    let mut fd = afc.open(remote_path, AfcFopenMode::RdOnly).await?;
    if let Some(parent) = Path::new(local_path).parent() {
        if !parent.as_os_str().is_empty() {
            tokio::fs::create_dir_all(parent).await?;
        }
    }
    let mut out = tokio::fs::File::create(local_path).await?;
    let mut total: u64 = 0;
    loop {
        let chunk = fd.read_n(256 * 1024).await?;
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

pub async fn fs_push(
    udid: Option<&str>,
    app_bundle_id: Option<&str>,
    local_path: &str,
    remote_path: &str,
) -> AptResult<u64> {
    let data = tokio::fs::read(local_path).await?;
    let total = data.len() as u64;
    let mut afc = open_afc(udid, app_bundle_id).await?;
    let mut fd = afc.open(remote_path, AfcFopenMode::WrOnly).await?;
    fd.write_entire(&data).await?;
    let _ = fd.close().await;
    Ok(total)
}

pub async fn fs_mkdir(
    udid: Option<&str>,
    app_bundle_id: Option<&str>,
    remote_path: &str,
) -> AptResult<()> {
    let mut afc = open_afc(udid, app_bundle_id).await?;
    afc.mk_dir(remote_path).await?;
    Ok(())
}

pub async fn fs_rm(
    udid: Option<&str>,
    app_bundle_id: Option<&str>,
    remote_path: &str,
    recursive: bool,
) -> AptResult<()> {
    let mut afc = open_afc(udid, app_bundle_id).await?;
    if recursive {
        afc.remove_all(remote_path).await?;
    } else {
        afc.remove(remote_path).await?;
    }
    Ok(())
}
