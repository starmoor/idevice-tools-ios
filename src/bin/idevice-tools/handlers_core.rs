use idevicetools::app::{
    app_install, app_list, app_uninstall, install_profile, list_profiles, remove_profile,
};
use idevicetools::conn::{
    export_pairing_file, list_devices, pair_device, set_wifi_debugging, unpair_device,
};
use idevicetools::crash::{crash_flush, crash_ls, crash_pull, crash_rm};
use idevicetools::devmode::{devmode_status, run_devmode_action, DevModeAction};
use idevicetools::discover::{discover_lan_devices_with_backend, DiscoverBackend};
use idevicetools::forward::forward_port;
use idevicetools::fs::{fs_ls, fs_mkdir, fs_pull, fs_push, fs_rename, fs_rm, fs_stat, FsScope};
use idevicetools::inspect::{
    battery_report, diag_ioregistry, diag_mobilegestalt, inspect_device, lockdown_get,
    set_device_name,
};
use idevicetools::notify::{notify_observe, notify_post};
use idevicetools::power::{run_power_action, PowerAction};
use idevicetools::springboard::{
    get_icon_state, get_orientation, save_app_icon_png, save_wallpaper_png, WallpaperKind,
};
use idevicetools::store::{
    forget_wireless_device, list_wireless_devices, set_wireless_host, setup_wireless_device,
};
use idevicetools::syslog::stream_syslog;
use idevicetools::trace::{stream_trace, trace_pids};

use crate::cli::{
    AppCmd, Command, CrashCmd, DevmodeCmd, DiagCmd, FsCmd, InfoCmd, NotifyCmd, PowerCmd, SbCmd,
    WifiCmd,
};

fn fmt_gb(bytes: Option<u64>) -> String {
    match bytes {
        Some(b) => format!("{:.1} GB", (b as f64) / 1_000_000_000.0),
        None => "-".into(),
    }
}

fn fmt_opt<T: std::fmt::Display>(v: Option<T>) -> String {
    v.map(|x| x.to_string()).unwrap_or_else(|| "-".into())
}

pub(crate) async fn run_core(
    cmd: Command,
    udid: Option<&str>,
    raw_udid: Option<&str>,
    json: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    match cmd {
        Command::Devices {
            lan,
            timeout_ms,
            backend,
        } => {
            let devs = if lan {
                list_devices().await.unwrap_or_default()
            } else {
                list_devices().await?
            };
            if lan {
                let be = match backend.as_deref() {
                    Some(raw) => DiscoverBackend::from_str_name(raw)?,
                    None => DiscoverBackend::from_env(),
                };
                let lan_devs = discover_lan_devices_with_backend(None, timeout_ms, be).await?;
                if json {
                    let combined = serde_json::json!({
                        "usbmuxd": devs,
                        "lan": lan_devs,
                    });
                    println!("{}", serde_json::to_string_pretty(&combined)?);
                } else if devs.is_empty() && lan_devs.is_empty() {
                    println!("No Apple devices found.");
                } else {
                    for d in devs {
                        println!(
                            "{}  [{}]  {}  {}  iOS {}",
                            d.udid,
                            d.connection_type,
                            d.product_type.as_deref().unwrap_or("-"),
                            d.name.as_deref().unwrap_or("-"),
                            d.product_version.as_deref().unwrap_or("-"),
                        );
                    }
                    for l in lan_devs {
                        let ip = l.ipv4.as_deref().or(l.ipv6.as_deref()).unwrap_or("-");
                        println!(
                            "{}:{}  [lan:{}]  {}  ({})",
                            ip,
                            l.port,
                            l.protocol,
                            l.name,
                            l.hostname.as_deref().unwrap_or("-"),
                        );
                    }
                }
            } else if json {
                println!("{}", serde_json::to_string_pretty(&devs)?);
            } else if devs.is_empty() {
                println!("No Apple devices connected.");
            } else {
                for d in devs {
                    println!(
                        "{}  [{}]  {}  {}  iOS {}",
                        d.udid,
                        d.connection_type,
                        d.product_type.as_deref().unwrap_or("-"),
                        d.name.as_deref().unwrap_or("-"),
                        d.product_version.as_deref().unwrap_or("-"),
                    );
                }
            }
        }
        Command::Discover {
            timeout_ms,
            backend,
        } => {
            let be = match backend.as_deref() {
                Some(raw) => DiscoverBackend::from_str_name(raw)?,
                None => DiscoverBackend::from_env(),
            };
            let lan_devs = discover_lan_devices_with_backend(None, timeout_ms, be).await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&lan_devs)?);
            } else if lan_devs.is_empty() {
                println!("No Apple devices discovered on LAN.");
            } else {
                for l in lan_devs {
                    let ip = l.ipv4.as_deref().or(l.ipv6.as_deref()).unwrap_or("-");
                    println!(
                        "{}:{}  [{}]  {}  ({})",
                        ip,
                        l.port,
                        l.protocol,
                        l.name,
                        l.hostname.as_deref().unwrap_or("-"),
                    );
                }
            }
        }
        Command::Pair => {
            let id = pair_device(udid).await?;
            println!("Paired with {id}");
        }
        Command::Unpair => {
            let id = unpair_device(udid).await?;
            println!("Unpaired {id}");
        }
        Command::Inspect => {
            let rep = inspect_device(udid).await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&rep)?);
            } else {
                println!(
                    "Device:       {} ({})",
                    rep.device_name.as_deref().unwrap_or("-"),
                    rep.product_type.as_deref().unwrap_or("-")
                );
                println!("UDID:         {}", rep.udid);
                println!(
                    "Model:        {} {} ({} / {})",
                    rep.model_number.as_deref().unwrap_or("-"),
                    rep.region_info.as_deref().unwrap_or(""),
                    rep.hardware_model.as_deref().unwrap_or("-"),
                    rep.hardware_platform.as_deref().unwrap_or("-")
                );
                println!("Serial:       {}", rep.serial_number.as_deref().unwrap_or("-"));
                println!(
                    "OS Version:   {} ({})",
                    rep.product_version.as_deref().unwrap_or("-"),
                    rep.build_version.as_deref().unwrap_or("-")
                );
                println!(
                    "Activation:   {} (paired: {}, passcode: {})",
                    rep.activation_state.as_deref().unwrap_or("-"),
                    rep.paired,
                    fmt_opt(rep.password_protected)
                );
                println!(
                    "Wi-Fi / BT:   {} / {}",
                    rep.wifi_address.as_deref().unwrap_or("-"),
                    rep.bluetooth_address.as_deref().unwrap_or("-")
                );
                println!(
                    "Sync / Bak:   wifi_sync={}  encrypted_backup={}  icloud_backup={}",
                    fmt_opt(rep.wifi_sync_enabled),
                    fmt_opt(rep.backup_encrypted),
                    fmt_opt(rep.icloud_backup_enabled)
                );
                println!(
                    "Storage:      {} available / {} total",
                    fmt_gb(rep.disk.available_data_bytes),
                    fmt_gb(rep.disk.total_disk_bytes)
                );
                println!(
                    "Battery:      {}%  cycles={}  health={}%  ({}/{} mAh)",
                    fmt_opt(rep.battery.current_capacity),
                    fmt_opt(rep.battery.cycle_count),
                    rep.battery
                        .health_percent
                        .map(|v| format!("{v:.1}"))
                        .unwrap_or_else(|| "-".into()),
                    fmt_opt(rep.battery.nominal_charge_capacity_mah),
                    fmt_opt(rep.battery.design_capacity_mah),
                );
            }
        }
        Command::Battery => {
            let rep = battery_report(udid).await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&rep)?);
            } else {
                println!("Level:        {}%", fmt_opt(rep.current_capacity));
                println!("Charging:     {}", fmt_opt(rep.is_charging));
                println!("Cycles:       {}", fmt_opt(rep.cycle_count));
                println!("Design:       {} mAh", fmt_opt(rep.design_capacity_mah));
                println!(
                    "Nominal Max:  {} mAh",
                    fmt_opt(rep.nominal_charge_capacity_mah)
                );
                println!("Raw Max:      {} mAh", fmt_opt(rep.raw_max_capacity_mah));
                println!(
                    "Health:       {}%",
                    rep.health_percent
                        .map(|v| format!("{v:.1}"))
                        .unwrap_or_else(|| "-".into())
                );
                println!(
                    "Temperature:  {} C",
                    rep.temperature_c
                        .map(|v| format!("{v:.1}"))
                        .unwrap_or_else(|| "-".into())
                );
                println!("Voltage:      {} mV", fmt_opt(rep.voltage_mv));
                println!("Current:      {} mA", fmt_opt(rep.instant_amperage_ma));
                if let Some(w) = rep.adapter_watts {
                    println!("Adapter:      {w} W");
                }
                if let Some(s) = rep.battery_serial {
                    println!("Serial:       {s}");
                }
            }
        }
        Command::Info { action } => match action {
            InfoCmd::Get { domain, key } => {
                let v = lockdown_get(udid, domain.as_deref(), key.as_deref()).await?;
                println!("{}", serde_json::to_string_pretty(&v)?);
            }
            InfoCmd::SetName { name } => {
                set_device_name(udid, &name).await?;
                println!("Device renamed to {name}");
            }
        },
        Command::Diag { action } => match action {
            DiagCmd::Mobilegestalt { keys } => {
                let v = diag_mobilegestalt(udid, keys).await?;
                println!("{}", serde_json::to_string_pretty(&v)?);
            }
            DiagCmd::Ioreg { plane, name, class } => {
                let v = diag_ioregistry(
                    udid,
                    plane.as_deref(),
                    name.as_deref(),
                    class.as_deref(),
                )
                .await?;
                println!("{}", serde_json::to_string_pretty(&v)?);
            }
        },
        Command::Fs {
            app,
            container,
            action,
        } => {
            let scope = FsScope::from_parts(app.as_deref(), container);
            match action {
                FsCmd::Stat { path } => {
                    let e = fs_stat(udid, &scope, &path).await?;
                    if json {
                        println!("{}", serde_json::to_string_pretty(&e)?);
                    } else {
                        let kind = if e.is_dir { "dir" } else { "file" };
                        println!("{kind}  {} bytes  {}  {}", e.size, e.modified, e.path);
                    }
                }
                FsCmd::Ls { path } => {
                    let entries = fs_ls(udid, &scope, &path).await?;
                    if json {
                        println!("{}", serde_json::to_string_pretty(&entries)?);
                    } else {
                        for e in entries {
                            let kind = if e.is_dir { "d" } else { "-" };
                            println!("{kind} {:>10}  {}  {}", e.size, e.modified, e.name);
                        }
                    }
                }
                FsCmd::Pull { remote, local } => {
                    let n = fs_pull(udid, &scope, &remote, &local).await?;
                    println!("Pulled {n} bytes -> {local}");
                }
                FsCmd::Push { local, remote } => {
                    let n = fs_push(udid, &scope, &local, &remote).await?;
                    println!("Pushed {n} bytes -> {remote}");
                }
                FsCmd::Mkdir { path } => {
                    fs_mkdir(udid, &scope, &path).await?;
                    println!("Created {path}");
                }
                FsCmd::Mv { src, dst } => {
                    fs_rename(udid, &scope, &src, &dst).await?;
                    println!("Renamed {src} -> {dst}");
                }
                FsCmd::Rm { path, recursive } => {
                    fs_rm(udid, &scope, &path, recursive).await?;
                    println!("Removed {path}");
                }
            }
        }
        Command::App { action } => match action {
            AppCmd::List { app_type } => {
                let apps = app_list(udid, Some(&app_type)).await?;
                if json {
                    println!("{}", serde_json::to_string_pretty(&apps)?);
                } else {
                    for a in apps {
                        println!("{:<42} {:<12} {}", a.bundle_id, a.short_version, a.name);
                    }
                }
            }
            AppCmd::Install { ipa } => {
                app_install(udid, &ipa).await?;
                println!("Installed {ipa}");
            }
            AppCmd::Uninstall { bundle_id } => {
                app_uninstall(udid, &bundle_id).await?;
                println!("Uninstalled {bundle_id}");
            }
            AppCmd::Profiles => {
                let list = list_profiles(udid).await?;
                if json {
                    println!("{}", serde_json::to_string_pretty(&list)?);
                } else {
                    for p in list {
                        println!(
                            "{}  {}  ({})  exp={}",
                            p.uuid, p.name, p.team_name, p.expiration_date
                        );
                    }
                }
            }
            AppCmd::ProfileInstall { path } => {
                install_profile(udid, &path).await?;
                println!("Installed profile {path}");
            }
            AppCmd::ProfileRm { uuid } => {
                remove_profile(udid, &uuid).await?;
                println!("Removed profile {uuid}");
            }
        },
        Command::Crash { action } => match action {
            CrashCmd::Flush => {
                crash_flush(udid).await?;
                println!("Flushed crash reports");
            }
            CrashCmd::Ls { path } => {
                let entries = crash_ls(udid, Some(&path)).await?;
                if json {
                    println!("{}", serde_json::to_string_pretty(&entries)?);
                } else {
                    for e in entries {
                        let kind = if e.is_dir { "d" } else { "-" };
                        println!("{kind} {:>10}  {}  {}", e.size, e.modified, e.name);
                    }
                }
            }
            CrashCmd::Pull { remote, local } => {
                let n = crash_pull(udid, &remote, &local).await?;
                println!("Pulled {n} bytes -> {local}");
            }
            CrashCmd::Rm { path, recursive } => {
                crash_rm(udid, &path, recursive).await?;
                println!("Removed {path}");
            }
        },
        Command::Sb { action } => match action {
            SbCmd::Icon { bundle_id, output } => {
                let n = save_app_icon_png(udid, &bundle_id, &output).await?;
                println!("Saved {n} bytes -> {output}");
            }
            SbCmd::Wallpaper { output, lock } => {
                let kind = if lock {
                    WallpaperKind::LockScreen
                } else {
                    WallpaperKind::HomeScreen
                };
                let n = save_wallpaper_png(udid, kind, &output).await?;
                println!("Saved {n} bytes -> {output}");
            }
            SbCmd::Orientation => {
                let info = get_orientation(udid).await?;
                if json {
                    println!("{}", serde_json::to_string_pretty(&info)?);
                } else {
                    println!("{} ({})", info.name, info.code);
                }
            }
            SbCmd::IconState => {
                let state = get_icon_state(udid).await?;
                println!("{}", serde_json::to_string_pretty(&state)?);
            }
        },
        Command::Forward {
            local_port,
            device_port,
            bind,
        } => {
            forward_port(udid, &bind, local_port, device_port, |h, lp, u, dp| {
                println!("Forwarding {h}:{lp} -> {u}:{dp} (Ctrl-C to stop)");
            })
            .await?;
        }
        Command::Syslog { grep, limit } => {
            stream_syslog(udid, grep.as_deref(), limit, |line| {
                println!("{line}");
                true
            })
            .await?;
        }
        Command::Power { action } => {
            let act = match action {
                PowerCmd::Restart => PowerAction::Restart,
                PowerCmd::Shutdown => PowerAction::Shutdown,
                PowerCmd::Sleep => PowerAction::Sleep,
                PowerCmd::Recovery => PowerAction::Recovery,
            };
            run_power_action(udid, act).await?;
            println!("OK");
        }
        Command::Devmode { action } => match action {
            DevmodeCmd::Status => {
                let status = devmode_status(udid).await?;
                if json {
                    println!("{}", serde_json::to_string_pretty(&status)?);
                } else {
                    println!("{}", if status.enabled { "enabled" } else { "disabled" });
                }
            }
            DevmodeCmd::Reveal => {
                run_devmode_action(udid, DevModeAction::Reveal).await?;
                println!("OK");
            }
            DevmodeCmd::Enable => {
                run_devmode_action(udid, DevModeAction::Enable).await?;
                println!("OK");
            }
            DevmodeCmd::Accept => {
                run_devmode_action(udid, DevModeAction::Accept).await?;
                println!("OK");
            }
        },
        Command::Wifi { action } => match action {
            WifiCmd::Setup { alias, host } => {
                let rep =
                    setup_wireless_device(raw_udid, alias.as_deref(), host.as_deref()).await?;
                if json {
                    println!("{}", serde_json::to_string_pretty(&rep)?);
                } else {
                    println!(
                        "Saved wireless profile: {} (alias: {}, name: {})",
                        rep.record.udid,
                        rep.record.alias.as_deref().unwrap_or("-"),
                        rep.record.device_name.as_deref().unwrap_or("-"),
                    );
                    println!(
                        "  wifi_debug={}  lockdown_pairing={}  rsd_paired={}",
                        rep.wifi_debug_enabled,
                        rep.record.lockdown_pairing.as_deref().unwrap_or("-"),
                        rep.rsd_paired,
                    );
                    if let Some(ref p) = rep.record.rsd_pairing {
                        println!("  rsd_pairing={p}");
                    }
                    if let Some(ref err) = rep.rsd_error {
                        println!("  rsd_note={err}");
                    }
                }
            }
            WifiCmd::List => {
                let list = list_wireless_devices()?;
                if json {
                    println!("{}", serde_json::to_string_pretty(&list)?);
                } else if list.is_empty() {
                    println!("No saved wireless devices.");
                } else {
                    for d in list {
                        println!(
                            "{}  alias={}  host={}:{}  name={}  lockdown={}  rsd={}",
                            d.udid,
                            d.alias.as_deref().unwrap_or("-"),
                            d.host.as_deref().unwrap_or("-"),
                            d.rsd_port,
                            d.device_name.as_deref().unwrap_or("-"),
                            if d.lockdown_pairing.is_some() {
                                "yes"
                            } else {
                                "no"
                            },
                            if d.rsd_pairing.is_some() { "yes" } else { "no" },
                        );
                    }
                }
            }
            WifiCmd::SetHost { device, host, port } => {
                let rec = set_wireless_host(&device, &host, port)?;
                if json {
                    println!("{}", serde_json::to_string_pretty(&rec)?);
                } else {
                    println!(
                        "Updated {} -> {}:{}",
                        rec.alias.as_deref().unwrap_or(&rec.udid),
                        rec.host.as_deref().unwrap_or("-"),
                        rec.rsd_port,
                    );
                }
            }
            WifiCmd::Forget { device } => {
                let removed = forget_wireless_device(&device)?;
                if removed {
                    println!("Removed {device}");
                } else {
                    println!("Not found: {device}");
                }
            }
            WifiCmd::Enable => {
                set_wifi_debugging(udid, true).await?;
                println!("OK");
            }
            WifiCmd::Disable => {
                set_wifi_debugging(udid, false).await?;
                println!("OK");
            }
            WifiCmd::ExportPairing { output } => {
                let n = export_pairing_file(udid, &output).await?;
                println!("Exported {n} bytes -> {output}");
            }
        },
        Command::Trace {
            pid,
            grep,
            limit,
            pids,
        } => {
            if pids {
                let list = trace_pids(udid).await?;
                if json {
                    println!("{}", serde_json::to_string_pretty(&list)?);
                } else {
                    for p in list {
                        println!("{p}");
                    }
                }
            } else {
                stream_trace(udid, pid, grep.as_deref(), limit, |entry| {
                    if json {
                        if let Ok(j) = serde_json::to_string(entry) {
                            println!("{j}");
                        }
                    } else {
                        let sub = entry.subsystem.as_deref().unwrap_or("-");
                        println!(
                            "{} [{}] {}({}) [{}]: {}",
                            entry.timestamp,
                            entry.level,
                            entry.image,
                            entry.pid,
                            sub,
                            entry.message
                        );
                    }
                    true
                })
                .await?;
            }
        }
        Command::Notify { action } => match action {
            NotifyCmd::Watch { names, limit } => {
                notify_observe(udid, &names, limit, |ev| {
                    println!("{ev}");
                    true
                })
                .await?;
            }
            NotifyCmd::Post { name } => {
                notify_post(udid, &name).await?;
                println!("OK");
            }
        },
        _ => unreachable!("non-core command dispatched to run_core"),
    }
    Ok(())
}
