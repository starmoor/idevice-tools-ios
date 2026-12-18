use idevicetools::app::{
    app_install, app_list, app_uninstall, install_profile, list_profiles, remove_profile,
};
use idevicetools::conn::{list_devices, pair_device, unpair_device};
use idevicetools::crash::{crash_flush, crash_ls, crash_pull, crash_rm};
use idevicetools::devmode::{devmode_status, run_devmode_action, DevModeAction};
use idevicetools::forward::forward_port;
use idevicetools::fs::{fs_ls, fs_mkdir, fs_pull, fs_push, fs_rename, fs_rm, fs_stat, FsScope};
use idevicetools::inspect::{
    battery_report, diag_ioregistry, diag_mobilegestalt, inspect_device, lockdown_get,
    set_device_name,
};
use idevicetools::power::{run_power_action, PowerAction};
use idevicetools::springboard::{
    get_icon_state, get_orientation, save_app_icon_png, save_wallpaper_png, WallpaperKind,
};
use idevicetools::syslog::stream_syslog;
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "idevice-tools", version, about = "iOS/iPadOS device management CLI for jailbroken iOS")]
struct Cli {
    /// Target device UDID (defaults to first USB device)
    #[arg(short = 'u', long, global = true)]
    udid: Option<String>,

    /// Output structured JSON
    #[arg(long, global = true)]
    json: bool,

    #[command(subcommand)]
    cmd: Command,
}

#[derive(Subcommand)]
enum Command {
    /// List connected Apple devices
    Devices,
    /// Pair with target device (triggers Trust prompt if needed)
    Pair,
    /// Unpair and delete local pair record
    Unpair,
    /// Full hardware, battery, and storage inspection report
    Inspect,
    /// Detailed battery health and cycle count report
    Battery,
    /// Read/write raw lockdown properties
    Info {
        #[command(subcommand)]
        action: InfoCmd,
    },
    /// DiagnosticsRelay queries (MobileGestalt / IORegistry)
    Diag {
        #[command(subcommand)]
        action: DiagCmd,
    },
    /// File management over AFC / House Arrest
    Fs {
        /// Access an app's shared Documents (or full container with --container)
        #[arg(long)]
        app: Option<String>,
        /// Use House Arrest VendContainer instead of VendDocuments (dev-signed apps)
        #[arg(long)]
        container: bool,
        #[command(subcommand)]
        action: FsCmd,
    },
    /// Application and provisioning profile management
    App {
        #[command(subcommand)]
        action: AppCmd,
    },
    /// Crash report inspection and export
    Crash {
        #[command(subcommand)]
        action: CrashCmd,
    },
    /// SpringBoard assets (app icons, wallpapers, orientation, layout)
    Sb {
        #[command(subcommand)]
        action: SbCmd,
    },
    /// Forward a local TCP port to a device port over USB (iproxy equivalent)
    Forward {
        /// Local listen port
        local_port: u16,
        /// Target port on the connected Apple device
        device_port: u16,
        /// Local bind address
        #[arg(long, default_value = "127.0.0.1")]
        bind: String,
    },
    /// Stream live device syslog
    Syslog {
        /// Substring filter
        #[arg(long)]
        grep: Option<String>,
        /// Stop after N matching lines (0 = unlimited)
        #[arg(short = 'n', long, default_value_t = 0)]
        limit: usize,
    },
    /// Power and recovery controls
    Power {
        #[command(subcommand)]
        action: PowerCmd,
    },
    /// Developer Mode controls via AMFI
    Devmode {
        #[command(subcommand)]
        action: DevmodeCmd,
    },
}

#[derive(Subcommand)]
enum InfoCmd {
    /// Query lockdown value(s) by optional domain and key
    Get {
        #[arg(short = 'd', long)]
        domain: Option<String>,
        key: Option<String>,
    },
    /// Rename the connected device
    SetName { name: String },
}

#[derive(Subcommand)]
enum DiagCmd {
    /// Query one or more MobileGestalt keys
    Mobilegestalt { keys: Vec<String> },
    /// Query an IORegistry entry
    Ioreg {
        #[arg(long)]
        plane: Option<String>,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        class: Option<String>,
    },
}

#[derive(Subcommand)]
enum FsCmd {
    Stat { path: String },
    Ls {
        #[arg(default_value = "/")]
        path: String,
    },
    Pull { remote: String, local: String },
    Push { local: String, remote: String },
    Mkdir { path: String },
    Mv { src: String, dst: String },
    Rm {
        path: String,
        #[arg(short = 'r', long)]
        recursive: bool,
    },
}

#[derive(Subcommand)]
enum AppCmd {
    /// List installed apps (User, System, Any)
    List {
        #[arg(long, default_value = "User")]
        app_type: String,
    },
    /// Install a local .ipa file
    Install { ipa: String },
    /// Uninstall an app by bundle ID
    Uninstall { bundle_id: String },
    /// List installed provisioning profiles
    Profiles,
    /// Install a .mobileprovision file
    ProfileInstall { path: String },
    /// Remove a provisioning profile by UUID
    ProfileRm { uuid: String },
}

#[derive(Subcommand)]
enum CrashCmd {
    /// Flush pending crash logs via crashreportmover
    Flush,
    /// List crash log files
    Ls {
        #[arg(default_value = "/")]
        path: String,
    },
    /// Pull a crash log file to a local path
    Pull { remote: String, local: String },
    /// Remove a crash log file or directory
    Rm {
        path: String,
        #[arg(short = 'r', long)]
        recursive: bool,
    },
}

#[derive(Subcommand)]
enum SbCmd {
    /// Save an app's PNG icon to a local file
    Icon { bundle_id: String, output: String },
    /// Save the device wallpaper preview PNG (home or lock)
    Wallpaper {
        output: String,
        #[arg(long)]
        lock: bool,
    },
    /// Show current SpringBoard interface orientation
    Orientation,
    /// Dump home screen icon layout as JSON
    IconState,
}

#[derive(Subcommand)]
enum PowerCmd {
    Restart,
    Shutdown,
    Sleep,
    Recovery,
}

#[derive(Subcommand)]
enum DevmodeCmd {
    /// Query whether Developer Mode is enabled
    Status,
    /// Reveal the Developer Mode toggle in Settings -> Privacy & Security
    Reveal,
    /// Enable Developer Mode (triggers a reboot on iOS)
    Enable,
    /// Show the post-reboot Developer Mode confirmation prompt
    Accept,
}

fn fmt_gb(bytes: Option<u64>) -> String {
    match bytes {
        Some(b) => format!("{:.1} GB", (b as f64) / 1_000_000_000.0),
        None => "-".into(),
    }
}

fn fmt_opt<T: std::fmt::Display>(v: Option<T>) -> String {
    v.map(|x| x.to_string()).unwrap_or_else(|| "-".into())
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    let udid = cli.udid.as_deref();

    let res: Result<(), Box<dyn std::error::Error>> = async {
        match cli.cmd {
            Command::Devices => {
                let devs = list_devices().await?;
                if cli.json {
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
                if cli.json {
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
                if cli.json {
                    println!("{}", serde_json::to_string_pretty(&rep)?);
                } else {
                    println!("Level:        {}%", fmt_opt(rep.current_capacity));
                    println!("Charging:     {}", fmt_opt(rep.is_charging));
                    println!("Cycles:       {}", fmt_opt(rep.cycle_count));
                    println!("Design:       {} mAh", fmt_opt(rep.design_capacity_mah));
                    println!("Nominal Max:  {} mAh", fmt_opt(rep.nominal_charge_capacity_mah));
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
                        if cli.json {
                            println!("{}", serde_json::to_string_pretty(&e)?);
                        } else {
                            let kind = if e.is_dir { "dir" } else { "file" };
                            println!("{kind}  {} bytes  {}  {}", e.size, e.modified, e.path);
                        }
                    }
                    FsCmd::Ls { path } => {
                        let entries = fs_ls(udid, &scope, &path).await?;
                        if cli.json {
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
                    if cli.json {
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
                    if cli.json {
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
                    if cli.json {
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
                    if cli.json {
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
                    if cli.json {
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
        }
        Ok(())
    }
    .await;

    if let Err(e) = res {
        eprintln!("idevice-tools: {e}");
        std::process::exit(1);
    }
}
