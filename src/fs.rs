use idevice::afc::opcode::AfcFopenMode;
use idevice::afc::AfcClient;
use idevice::house_arrest::HouseArrestClient;
use idevice::IdeviceService;
use serde::Serialize;
use std::path::Path;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::conn::provider_for;
use crate::error::AptResult;

const IO_CHUNK_BYTES: usize = 256 * 1024;

#[derive(Debug, Clone)]
pub enum FsScope {
    Media,
    AppDocuments(String),
    AppContainer(String),
}

impl FsScope {
    pub fn from_parts(app_bundle_id: Option<&str>, container: bool) -> Self {
        match app_bundle_id {
            Some(id) if container => Self::AppContainer(id.to_string()),
            Some(id) => Self::AppDocuments(id.to_string()),
            None => Self::Media,
        }
    }
}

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

async fn open_afc(udid: Option<&str>, scope: &FsScope) -> AptResult<AfcClient> {
    let (provider, _) = provider_for(udid).await?;
    match scope {
        FsScope::Media => Ok(AfcClient::connect(&provider).await?),
        FsScope::AppDocuments(bundle_id) => {
            let ha = HouseArrestClient::connect(&provider).await?;
            Ok(ha.vend_documents(bundle_id.clone()).await?)
        }
        FsScope::AppContainer(bundle_id) => {
            let ha = HouseArrestClient::connect(&provider).await?;
            Ok(ha.vend_container(bundle_id.clone()).await?)
        }
    }
}

pub(crate) fn join_remote(dir: &str, name: &str) -> String {
    if dir == "/" || dir.is_empty() {
        format!("/{name}")
    } else {
        format!("{}/{name}", dir.trim_end_matches('/'))
    }
}

pub(crate) fn file_name_from_remote(remote_path: &str) -> String {
    let trimmed = remote_path.trim_end_matches('/');
    if trimmed.is_empty() {
        return "/".to_string();
    }
    trimmed
        .rsplit('/')
        .next()
        .unwrap_or(trimmed)
        .to_string()
}

pub async fn fs_stat(
    udid: Option<&str>,
    scope: &FsScope,
    remote_path: &str,
) -> AptResult<FsEntry> {
    let mut afc = open_afc(udid, scope).await?;
    let info = afc.get_file_info(remote_path).await?;
    Ok(FsEntry {
        name: file_name_from_remote(remote_path),
        path: remote_path.to_string(),
        is_dir: info.st_ifmt == "S_IFDIR",
        size: info.size,
        modified: info.modified.format("%Y-%m-%d %H:%M:%S").to_string(),
        link_target: info.st_link_target,
    })
}

pub async fn fs_ls(
    udid: Option<&str>,
    scope: &FsScope,
    remote_path: &str,
) -> AptResult<Vec<FsEntry>> {
    let mut afc = open_afc(udid, scope).await?;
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
    scope: &FsScope,
    remote_path: &str,
    local_path: &str,
) -> AptResult<u64> {
    let mut afc = open_afc(udid, scope).await?;
    let mut fd = afc.open(remote_path, AfcFopenMode::RdOnly).await?;
    if let Some(parent) = Path::new(local_path).parent() {
        if !parent.as_os_str().is_empty() {
            tokio::fs::create_dir_all(parent).await?;
        }
    }
    let mut out = tokio::fs::File::create(local_path).await?;
    let mut total: u64 = 0;
    loop {
        let chunk = fd.read_n(IO_CHUNK_BYTES).await?;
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

/// Stream a local file to the device in 256 KB chunks to avoid OOM on large files.
pub async fn fs_push(
    udid: Option<&str>,
    scope: &FsScope,
    local_path: &str,
    remote_path: &str,
) -> AptResult<u64> {
    let mut file = tokio::fs::File::open(local_path).await?;
    let mut afc = open_afc(udid, scope).await?;
    let mut fd = afc.open(remote_path, AfcFopenMode::WrOnly).await?;
    let mut buf = vec![0u8; IO_CHUNK_BYTES];
    let mut total: u64 = 0;
    loop {
        let n = file.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        fd.write_entire(&buf[..n]).await?;
        total += n as u64;
    }
    let _ = fd.close().await;
    Ok(total)
}

pub async fn fs_mkdir(
    udid: Option<&str>,
    scope: &FsScope,
    remote_path: &str,
) -> AptResult<()> {
    let mut afc = open_afc(udid, scope).await?;
    afc.mk_dir(remote_path).await?;
    Ok(())
}

pub async fn fs_rename(
    udid: Option<&str>,
    scope: &FsScope,
    src_path: &str,
    dst_path: &str,
) -> AptResult<()> {
    let mut afc = open_afc(udid, scope).await?;
    afc.rename(src_path, dst_path).await?;
    Ok(())
}

pub async fn fs_rm(
    udid: Option<&str>,
    scope: &FsScope,
    remote_path: &str,
    recursive: bool,
) -> AptResult<()> {
    let mut afc = open_afc(udid, scope).await?;
    if recursive {
        afc.remove_all(remote_path).await?;
    } else {
        afc.remove(remote_path).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn join_remote_normalizes_slashes() {
        assert_eq!(join_remote("/", "DCIM"), "/DCIM");
        assert_eq!(join_remote("", "DCIM"), "/DCIM");
        assert_eq!(join_remote("/Downloads/", "a.txt"), "/Downloads/a.txt");
        assert_eq!(join_remote("/Downloads", "a.txt"), "/Downloads/a.txt");
    }

    #[test]
    fn file_name_from_remote_handles_edge_cases() {
        assert_eq!(file_name_from_remote("/"), "/");
        assert_eq!(file_name_from_remote("/Downloads/test.txt"), "test.txt");
        assert_eq!(file_name_from_remote("/Downloads/"), "Downloads");
    }
}
