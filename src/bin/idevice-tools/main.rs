mod cli;
mod handlers_core;
mod handlers_rsd;

use clap::Parser;
use idevicetools::conn::format_tcp_lockdown_uri;
use idevicetools::discover::discover_lan_devices;
use idevicetools::store::{find_wireless_device, resolve_pairing_file};
use idevicetools::tunnel::{
    RemoteTarget, RsdTarget, DEFAULT_REMOTE_HOSTNAME, DEFAULT_REMOTE_PAIRING_PORT,
};

use crate::cli::{Cli, Command, RemoteCmd, WifiCmd};

#[tokio::main]
async fn main() {
    let cli = Cli::parse();

    let is_rsd_cmd = matches!(
        cli.cmd,
        Command::Jit { .. }
            | Command::Location { .. }
            | Command::Ps { .. }
            | Command::Sysmon { .. }
            | Command::Screenshot { .. }
            | Command::Remote { .. }
    );

    let is_rsd_or_recovery_handler = matches!(
        cli.cmd,
        Command::Ddi { .. }
            | Command::Jit { .. }
            | Command::Location { .. }
            | Command::Remote { .. }
            | Command::Recovery { .. }
            | Command::Ps { .. }
            | Command::Sysmon { .. }
            | Command::Screenshot { .. }
    );

    // Local store, LAN discovery, and USB-only pairing/recovery commands should
    // not trigger global --host/--target wireless URI resolution.
    let skip_wireless_target = matches!(
        cli.cmd,
        Command::Devices { .. }
            | Command::Discover { .. }
            | Command::Pair
            | Command::Unpair
            | Command::Recovery { .. }
            | Command::Wifi {
                action: WifiCmd::Setup { .. }
                    | WifiCmd::List
                    | WifiCmd::SetHost { .. }
                    | WifiCmd::Forget { .. }
            }
            | Command::Remote {
                action: RemoteCmd::PairUsb { .. } | RemoteCmd::DisplayStreamRemote { .. }
            }
    );

    // Resolve saved wireless device record when --target or --host is provided.
    let saved_rec = if skip_wireless_target {
        None
    } else if let Some(ref t) = cli.target {
        match find_wireless_device(t) {
            Ok(Some(rec)) => Some(rec),
            Ok(None) => {
                eprintln!(
                    "idevice-tools: saved wireless target '{t}' not found (run `idevice-tools wifi list`)"
                );
                std::process::exit(2);
            }
            Err(e) => {
                eprintln!("idevice-tools: failed to read wireless store: {e}");
                std::process::exit(1);
            }
        }
    } else if let Some(ref h) = cli.host {
        find_wireless_device(h).ok().flatten()
    } else {
        None
    };

    let mut resolved_host: Option<String> = if skip_wireless_target {
        None
    } else {
        cli.host
            .clone()
            .or_else(|| saved_rec.as_ref().and_then(|r| r.host.clone()))
    };
    let mut resolved_port: u16 = cli
        .port
        .or_else(|| saved_rec.as_ref().map(|r| r.rsd_port))
        .unwrap_or(DEFAULT_REMOTE_PAIRING_PORT);
    let resolved_hostname: String = saved_rec
        .as_ref()
        .map(|r| r.hostname.clone())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEFAULT_REMOTE_HOSTNAME.to_string());

    // If --target was given without a saved host IP, try quick LAN mDNS discovery to resolve it.
    if !skip_wireless_target && resolved_host.is_none() && saved_rec.is_some() {
        let rec = saved_rec.as_ref().unwrap();
        if let Ok(lan) = discover_lan_devices(None, 1500).await {
            let want_proto = if is_rsd_cmd {
                "remotepairing"
            } else {
                "lockdown"
            };
            let matches_rec = |d: &idevicetools::discover::LanDevice| {
                let host = d.hostname.as_deref().unwrap_or("");
                let host_base = host.trim_end_matches('.').trim_end_matches(".local");
                let check = |needle: &str| {
                    d.name.eq_ignore_ascii_case(needle)
                        || (!host_base.is_empty() && host_base.eq_ignore_ascii_case(needle))
                        || (!host.is_empty() && host.eq_ignore_ascii_case(needle))
                };
                rec.device_name.as_deref().is_some_and(check)
                    || rec.alias.as_deref().is_some_and(check)
            };
            let matched = lan
                .iter()
                .find(|d| d.protocol == want_proto && matches_rec(d));
            if let Some(m) = matched {
                resolved_host = m.ipv4.clone().or_else(|| m.ipv6.clone());
                if cli.port.is_none() && m.port != 0 && is_rsd_cmd {
                    resolved_port = m.port;
                }
            }
        }
        if resolved_host.is_none() {
            eprintln!("idevice-tools: target has no saved IP and was not found on LAN; set one with `idevice-tools wifi set-host <target> <ip>` or pass --host <ip>");
            std::process::exit(2);
        }
    }

    let lookup_key = cli
        .target
        .as_deref()
        .or(resolved_host.as_deref())
        .or(cli.udid.as_deref());

    let resolved_lockdown_pairing: Option<String> = cli
        .pairing_file
        .clone()
        .or_else(|| saved_rec.as_ref().and_then(|r| r.lockdown_pairing.clone()))
        .or_else(|| resolve_pairing_file(lookup_key, false).ok().flatten());

    let resolved_rsd_pairing: Option<String> = cli
        .pairing_file
        .clone()
        .or_else(|| saved_rec.as_ref().and_then(|r| r.rsd_pairing.clone()))
        .or_else(|| resolve_pairing_file(lookup_key, true).ok().flatten());

    let tcp_lockdown_uri: Option<String> = if let Some(ref host) = resolved_host {
        if !is_rsd_cmd {
            match resolved_lockdown_pairing.as_deref() {
                Some(pf) => Some(format_tcp_lockdown_uri(host, pf)),
                None => {
                    eprintln!("idevice-tools: wireless Lockdown requires --pairing-file <.mobiledevicepairing> (or run `idevice-tools wifi setup` once over USB)");
                    std::process::exit(2);
                }
            }
        } else {
            None
        }
    } else {
        None
    };

    let udid: Option<&str> = tcp_lockdown_uri.as_deref().or(cli.udid.as_deref());
    let rsd_target: RsdTarget<'_> = if let Some(ref host) = resolved_host {
        if is_rsd_cmd {
            match resolved_rsd_pairing.as_deref() {
                Some(pf) => RsdTarget::Remote(RemoteTarget {
                    host: host.as_str(),
                    port: resolved_port,
                    pairing_file: pf,
                    hostname: resolved_hostname.as_str(),
                }),
                None => {
                    eprintln!("idevice-tools: wireless RSD requires --pairing-file <rp.plist> (or run `idevice-tools wifi setup` once over USB)");
                    std::process::exit(2);
                }
            }
        } else {
            RsdTarget::Usb(cli.udid.as_deref())
        }
    } else {
        RsdTarget::Usb(cli.udid.as_deref())
    };

    let res = if is_rsd_or_recovery_handler {
        handlers_rsd::run_rsd_and_recovery(cli.cmd, udid, rsd_target, cli.json).await
    } else {
        handlers_core::run_core(cli.cmd, udid, cli.udid.as_deref(), cli.json).await
    };

    if let Err(e) = res {
        eprintln!("idevice-tools: {e}");
        std::process::exit(1);
    }
}
