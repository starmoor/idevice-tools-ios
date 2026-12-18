use idevice::notification_proxy::NotificationProxyClient;
use idevice::IdeviceService;

use crate::conn::provider_for;
use crate::error::IdtResult;

pub const DEFAULT_NOTIFICATIONS: &[&str] = &[
    "com.apple.mobile.application_installed",
    "com.apple.mobile.application_uninstalled",
    "com.apple.springboard.lockstate",
    "com.apple.springboard.hasBlankedScreen",
    "com.apple.mobile.data_sync.sync_did_start",
    "com.apple.mobile.data_sync.sync_did_finish",
];

/// Posts a Darwin notification to the target device via notification_proxy.
pub async fn notify_post(udid: Option<&str>, name: &str) -> IdtResult<()> {
    let (provider, _) = provider_for(udid).await?;
    let mut np = NotificationProxyClient::connect(&provider).await?;
    np.post_notification(name).await?;
    let _ = np.shutdown().await;
    Ok(())
}

/// Observes Darwin notifications on the target device via notification_proxy.
/// If `names` is empty, observes `DEFAULT_NOTIFICATIONS`.
/// `max_events == 0` streams until `on_event` returns false.
pub async fn notify_observe<F>(
    udid: Option<&str>,
    names: &[String],
    max_events: usize,
    mut on_event: F,
) -> IdtResult<()>
where
    F: FnMut(&str) -> bool,
{
    let (provider, _) = provider_for(udid).await?;
    let mut np = NotificationProxyClient::connect(&provider).await?;
    if names.is_empty() {
        np.observe_notifications(DEFAULT_NOTIFICATIONS).await?;
    } else {
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        np.observe_notifications(&refs).await?;
    }

    let mut count = 0usize;
    loop {
        let ev = np.receive_notification().await?;
        let keep_going = on_event(&ev);
        count += 1;
        if !keep_going || (max_events > 0 && count >= max_events) {
            break;
        }
    }
    let _ = np.shutdown().await;
    Ok(())
}
