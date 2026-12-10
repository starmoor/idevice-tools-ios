use idevice::syslog_relay::SyslogRelayClient;
use idevice::IdeviceService;

use crate::conn::provider_for;
use crate::error::IdtResult;

pub async fn stream_syslog<F>(
    udid: Option<&str>,
    filter: Option<&str>,
    max_lines: usize,
    mut on_line: F,
) -> IdtResult<usize>
where
    F: FnMut(&str) -> bool,
{
    let (provider, _) = provider_for(udid).await?;
    let mut client = SyslogRelayClient::connect(&provider).await?;
    let mut emitted = 0usize;

    loop {
        let line = client.next().await?;
        let trimmed = line.trim_end_matches(&['\r', '\n', '\0'][..]);
        if let Some(pat) = filter {
            if !trimmed.contains(pat) {
                continue;
            }
        }
        emitted += 1;
        if !on_line(trimmed) {
            break;
        }
        if max_lines > 0 && emitted >= max_lines {
            break;
        }
    }
    Ok(emitted)
}
