use tokio::io::copy_bidirectional;
use tokio::net::TcpListener;

use crate::conn::{connect_usbmuxd, resolve_device, IDT_LABEL};
use crate::error::{IdtError, IdtResult};

/// Forward a local TCP port to a TCP port on the USB-attached iOS device (iproxy equivalent).
/// Runs until interrupted (Ctrl-C) or the listener fails.
pub async fn forward_port(
    udid: Option<&str>,
    bind_host: &str,
    local_port: u16,
    device_port: u16,
    mut on_ready: impl FnMut(&str, u16, &str, u16),
) -> IdtResult<()> {
    let (dev, _) = resolve_device(udid).await?;
    let device_id = dev.device_id;
    let udid_str = dev.udid.clone();

    let bind_addr = format!("{bind_host}:{local_port}");
    let listener = TcpListener::bind(&bind_addr).await?;
    let actual_port = listener.local_addr()?.port();
    on_ready(bind_host, actual_port, &udid_str, device_port);

    loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {
                break;
            }
            accepted = listener.accept() => {
                let (mut local_stream, _) = accepted?;
                tokio::spawn(async move {
                    let Ok((mux, _)) = connect_usbmuxd().await else {
                        return;
                    };
                    let Ok(idev) = mux.connect_to_device(device_id, device_port, IDT_LABEL).await else {
                        return;
                    };
                    let Some(mut remote_stream) = idev.get_socket() else {
                        return;
                    };
                    let _ = copy_bidirectional(&mut local_stream, &mut remote_stream).await;
                });
            }
        }
    }

    Ok(())
}

/// Verify that a single connection to `device_port` can be opened (useful for diagnostics).
pub async fn probe_device_port(udid: Option<&str>, device_port: u16) -> IdtResult<()> {
    let (dev, _) = resolve_device(udid).await?;
    let (mux, _) = connect_usbmuxd().await?;
    let idev = mux
        .connect_to_device(dev.device_id, device_port, IDT_LABEL)
        .await
        .map_err(|e| IdtError::Service(format!("port {device_port}: {e}")))?;
    drop(idev);
    Ok(())
}
