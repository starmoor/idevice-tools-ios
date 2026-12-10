use idevice::afc::opcode::AfcFopenMode;
use idevice::afc::AfcClient;
use idevice::installation_proxy::InstallationProxyClient;
use idevice::misagent::MisagentClient;
use idevice::IdeviceService;
use serde::Serialize;
use std::path::Path;

use crate::conn::provider_for;
use crate::error::{AptError, AptResult};

#[derive(Debug, Clone, Serialize)]
pub struct AppInfo {
    pub bundle_id: String,
    pub name: String,
    pub version: String,
    pub short_version: String,
    pub app_type: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProfileInfo {
    pub uuid: String,
    pub name: String,
    pub team_name: String,
    pub expiration_date: String,
}

pub async fn app_list(udid: Option<&str>, app_type: Option<&str>) -> AptResult<Vec<AppInfo>> {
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
        });
    }
    out.sort_by(|a, b| a.bundle_id.cmp(&b.bundle_id));
    Ok(out)
}

pub async fn app_install(udid: Option<&str>, local_ipa_path: &str) -> AptResult<()> {
    let path = Path::new(local_ipa_path);
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| AptError::InvalidArg("invalid IPA path".into()))?;
    let data = tokio::fs::read(path).await?;

    let (provider, _) = provider_for(udid).await?;

    // Upload IPA into /PublicStaging via AFC first.
    let mut afc = AfcClient::connect(&provider).await?;
    let _ = afc.mk_dir("/PublicStaging").await;
    let remote_path = format!("/PublicStaging/{file_name}");
    {
        let mut fd = afc.open(&remote_path, AfcFopenMode::WrOnly).await?;
        fd.write_entire(&data).await?;
        let _ = fd.close().await;
    }

    let mut inst = InstallationProxyClient::connect(&provider).await?;
    inst.install(&remote_path, None).await?;
    let _ = afc.remove(&remote_path).await;
    Ok(())
}

pub async fn app_uninstall(udid: Option<&str>, bundle_id: &str) -> AptResult<()> {
    let (provider, _) = provider_for(udid).await?;
    let mut inst = InstallationProxyClient::connect(&provider).await?;
    inst.uninstall(bundle_id, None).await?;
    Ok(())
}

fn extract_xml_plist(der: &[u8]) -> Option<plist::Dictionary> {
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

pub async fn list_profiles(udid: Option<&str>) -> AptResult<Vec<ProfileInfo>> {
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
