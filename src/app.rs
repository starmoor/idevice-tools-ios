use idevice::afc::opcode::AfcFopenMode;
use idevice::afc::AfcClient;
use idevice::installation_proxy::InstallationProxyClient;
use idevice::misagent::MisagentClient;
use idevice::IdeviceService;
use serde::Serialize;
use std::path::Path;
use tokio::io::AsyncReadExt;

use crate::conn::provider_for;
use crate::error::{IdtError, IdtResult};

const IPA_CHUNK_BYTES: usize = 256 * 1024;

#[derive(Debug, Clone, Serialize)]
pub struct AppInfo {
    pub bundle_id: String,
    pub name: String,
    pub version: String,
    pub short_version: String,
    pub app_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_os_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signer_identity: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub static_disk_usage: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dynamic_disk_usage: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProfileInfo {
    pub uuid: String,
    pub name: String,
    pub team_name: String,
    pub expiration_date: String,
}

pub async fn app_list(udid: Option<&str>, app_type: Option<&str>) -> IdtResult<Vec<AppInfo>> {
    let (provider, _) = provider_for(udid).await?;
    let mut client = InstallationProxyClient::connect(&provider).await?;
    let apps = client.get_apps(app_type, None).await?;

    let mut out = Vec::with_capacity(apps.len());
    for (bundle_id, val) in apps {
        let d = val.as_dictionary();
        let get_s = |k: &str| -> String {
            d.and_then(|m| m.get(k))
                .and_then(|v| v.as_string())
                .unwrap_or("")
                .to_string()
        };
        let get_opt_s = |k: &str| -> Option<String> {
            d.and_then(|m| m.get(k))
                .and_then(|v| v.as_string())
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        };
        let get_u64 = |k: &str| -> Option<u64> {
            d.and_then(|m| m.get(k))
                .and_then(|v| v.as_unsigned_integer())
        };
        let name = {
            let n = get_s("CFBundleDisplayName");
            if n.is_empty() {
                get_s("CFBundleName")
            } else {
                n
            }
        };
        out.push(AppInfo {
            bundle_id,
            name,
            version: get_s("CFBundleVersion"),
            short_version: get_s("CFBundleShortVersionString"),
            app_type: get_s("ApplicationType"),
            min_os_version: get_opt_s("MinimumOSVersion"),
            signer_identity: get_opt_s("SignerIdentity"),
            static_disk_usage: get_u64("StaticDiskUsage"),
            dynamic_disk_usage: get_u64("DynamicDiskUsage"),
        });
    }
    out.sort_by(|a, b| a.bundle_id.cmp(&b.bundle_id));
    Ok(out)
}

pub async fn app_install(udid: Option<&str>, local_ipa_path: &str) -> IdtResult<()> {
    let path = Path::new(local_ipa_path);
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| IdtError::InvalidArg("invalid IPA path".into()))?;
    let mut file = tokio::fs::File::open(path).await?;

    let (provider, _) = provider_for(udid).await?;

    // Stream-upload IPA into /PublicStaging via AFC in chunks to avoid OOM.
    let mut afc = AfcClient::connect(&provider).await?;
    let _ = afc.mk_dir("/PublicStaging").await;
    let remote_path = format!("/PublicStaging/{file_name}");
    {
        let mut fd = afc.open(&remote_path, AfcFopenMode::WrOnly).await?;
        let mut buf = vec![0u8; IPA_CHUNK_BYTES];
        loop {
            let n = file.read(&mut buf).await?;
            if n == 0 {
                break;
            }
            fd.write_entire(&buf[..n]).await?;
        }
        let _ = fd.close().await;
    }

    let mut inst = InstallationProxyClient::connect(&provider).await?;
    let install_res = inst.install(&remote_path, None).await;
    let _ = afc.remove(&remote_path).await;
    install_res?;
    Ok(())
}

pub async fn app_uninstall(udid: Option<&str>, bundle_id: &str) -> IdtResult<()> {
    let (provider, _) = provider_for(udid).await?;
    let mut inst = InstallationProxyClient::connect(&provider).await?;
    inst.uninstall(bundle_id, None).await?;
    Ok(())
}

pub(crate) fn extract_xml_plist(der: &[u8]) -> Option<plist::Dictionary> {
    let start_tag = b"<?xml";
    let end_tag = b"</plist>";
    let start = der.windows(start_tag.len()).position(|w| w == start_tag)?;
    let end = der[start..]
        .windows(end_tag.len())
        .position(|w| w == end_tag)?;
    let xml = &der[start..start + end + end_tag.len()];
    plist::Value::from_reader_xml(xml)
        .ok()
        .and_then(|v| v.into_dictionary())
}

pub async fn list_profiles(udid: Option<&str>) -> IdtResult<Vec<ProfileInfo>> {
    let (provider, _) = provider_for(udid).await?;
    let mut client = MisagentClient::connect(&provider).await?;
    let raw_profiles = client.copy_all().await?;

    let mut out = Vec::with_capacity(raw_profiles.len());
    for raw in raw_profiles {
        if let Some(d) = extract_xml_plist(&raw) {
            let get_s = |k: &str| -> String {
                d.get(k)
                    .and_then(|v| v.as_string())
                    .unwrap_or("")
                    .to_string()
            };
            let exp = d
                .get("ExpirationDate")
                .and_then(|v| v.as_date())
                .map(|dt| dt.to_xml_format())
                .unwrap_or_default();
            out.push(ProfileInfo {
                uuid: get_s("UUID"),
                name: get_s("Name"),
                team_name: get_s("TeamName"),
                expiration_date: exp,
            });
        }
    }
    Ok(out)
}

pub async fn install_profile(udid: Option<&str>, local_profile_path: &str) -> IdtResult<()> {
    let data = tokio::fs::read(local_profile_path).await?;
    let (provider, _) = provider_for(udid).await?;
    let mut client = MisagentClient::connect(&provider).await?;
    client.install(data).await?;
    Ok(())
}

pub async fn remove_profile(udid: Option<&str>, profile_uuid: &str) -> IdtResult<()> {
    let (provider, _) = provider_for(udid).await?;
    let mut client = MisagentClient::connect(&provider).await?;
    client.remove(profile_uuid).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_xml_plist_from_cms_wrapper() {
        let mut sample = vec![0x30u8, 0x82, 0x01, 0x00];
        sample.extend_from_slice(
            concat!(
                "FAKE_DER_PREFIX",
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>",
                "<plist version=\"1.0\"><dict>",
                "<key>UUID</key><string>1111-2222</string>",
                "<key>Name</key><string>Test Profile</string>",
                "</dict></plist>",
                "TRAILING_SIG_BYTES"
            )
            .as_bytes(),
        );
        let d = extract_xml_plist(&sample).expect("should parse XML plist");
        assert_eq!(d.get("UUID").and_then(|v| v.as_string()), Some("1111-2222"));
        assert_eq!(d.get("Name").and_then(|v| v.as_string()), Some("Test Profile"));
    }
}
