use idevice::os_trace_relay::{OsTraceLog, OsTraceRelayClient};
use idevice::IdeviceService;
use serde::Serialize;

use crate::conn::provider_for;
use crate::error::IdtResult;

#[derive(Debug, Clone, Serialize)]
pub struct TraceEntry {
    pub pid: u32,
    pub timestamp: String,
    pub level: String,
    pub image: String,
    pub subsystem: Option<String>,
    pub category: Option<String>,
    pub message: String,
}

impl From<OsTraceLog> for TraceEntry {
    fn from(log: OsTraceLog) -> Self {
        let (subsystem, category) = match log.label {
            Some(l) => (Some(l.subsystem), Some(l.category)),
            None => (None, None),
        };
        Self {
            pid: log.pid,
            timestamp: log.timestamp.to_string(),
            level: format!("{:?}", log.level),
            image: log.image_name,
            subsystem,
            category,
            message: log.message,
        }
    }
}

/// Lists active PIDs reported by os_trace_relay.
pub async fn trace_pids(udid: Option<&str>) -> IdtResult<Vec<u64>> {
    let (provider, _) = provider_for(udid).await?;
    let mut client = OsTraceRelayClient::connect(&provider).await?;
    let pids = client.get_pid_list().await?;
    Ok(pids)
}

/// Streams structured OSLog entries from os_trace_relay.
/// `max_lines == 0` streams until `on_entry` returns false.
pub async fn stream_trace<F>(
    udid: Option<&str>,
    pid: Option<u32>,
    filter: Option<&str>,
    max_lines: usize,
    mut on_entry: F,
) -> IdtResult<()>
where
    F: FnMut(&TraceEntry) -> bool,
{
    let (provider, _) = provider_for(udid).await?;
    let client = OsTraceRelayClient::connect(&provider).await?;
    let mut rx = client.start_trace(pid).await?;
    let mut count = 0usize;
    loop {
        let raw = rx.next().await?;
        let entry = TraceEntry::from(raw);
        if let Some(needle) = filter {
            if !entry.message.contains(needle)
                && !entry.image.contains(needle)
                && !entry
                    .subsystem
                    .as_deref()
                    .unwrap_or("")
                    .contains(needle)
            {
                continue;
            }
        }
        let keep_going = on_entry(&entry);
        count += 1;
        if !keep_going || (max_lines > 0 && count >= max_lines) {
            break;
        }
    }
    Ok(())
}
