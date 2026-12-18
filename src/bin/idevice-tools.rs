use idevicetools::app::{
    app_install, app_list, app_uninstall, install_profile, list_profiles, remove_profile,
};
use idevicetools::conn::{
    export_pairing_file, list_devices, pair_device, set_wifi_debugging, unpair_device,
};
use idevicetools::crash::{crash_flush, crash_ls, crash_pull, crash_rm};
use idevicetools::devmode::{devmode_status, run_devmode_action, DevModeAction};
use idevicetools::forward::forward_port;
use idevicetools::fs::{fs_ls, fs_mkdir, fs_pull, fs_push, fs_rename, fs_rm, fs_stat, FsScope};
use idevicetools::inspect::{
    battery_report, diag_ioregistry, diag_mobilegestalt, inspect_device, lockdown_get,
    set_device_name,
};
use idevicetools::jit::{jit_enable_app, jit_enable_pid};
use idevicetools::location::{location_clear, location_set};
use idevicetools::notify::{notify_observe, notify_post};
use idevicetools::power::{run_power_action, PowerAction};
use idevicetools::process::{ps_kill, ps_launch, ps_list, sysmon_sample};
use idevicetools::recovery::{enter_recovery, exit_recovery, recovery_command, recovery_info};
use idevicetools::remote::{
    display_status, display_stop, display_stream_hevc, display_stream_hevc_remote,
    display_support_info, hid_drag, hid_tap, pasteboard_get_text,
    pasteboard_set_text,
};
use idevicetools::screenshot::save_screenshot;
use idevicetools::springboard::{
    get_icon_state, get_orientation, save_app_icon_png, save_wallpaper_png, WallpaperKind,
};
use idevicetools::syslog::stream_syslog;
use idevicetools::trace::{stream_trace, trace_pids};
use idevicetools::tunnel::{
    ddi_list, ddi_mount_developer, ddi_mount_personalized, ddi_unmount, remote_pair_usb,
};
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
    /// Developer Disk Image mounting (classic & iOS 17+ personalized via TSS)
    Ddi {
        #[command(subcommand)]
        action: DdiCmd,
    },
    /// Enable JIT for an app or running PID over RSD
    Jit {
        #[command(subcommand)]
        action: JitCmd,
    },
    /// Simulate GPS location (lockdown <=iOS 16 / RSD DVT iOS 17+)
    Location {
        #[command(subcommand)]
        action: LocationCmd,
    },
    /// Remote control over CoreDevice RSD (pasteboard, displayservice, HID)
    Remote {
        #[command(subcommand)]
        action: RemoteCmd,
    },
    /// Recovery / DFU mode controls (exit recovery, query iBoot info, send command)
    Recovery {
        #[command(subcommand)]
        action: RecoveryCmd,
    },
    /// Process management (list, launch, kill) via DVT RSD
    Ps {
        #[command(subcommand)]
        action: PsCmd,
    },
    /// Sample CPU/memory/process metrics via DVT sysmontap
    Sysmon {
        /// Sampling interval in milliseconds
        #[arg(long, default_value_t = 500)]
        interval_ms: u32,
        /// Number of samples to collect
        #[arg(short = 'n', long, default_value_t = 1)]
        count: usize,
    },
    /// Capture a lossless screenshot to a local file
    Screenshot {
        /// Output image path (e.g. screen.png)
        output: String,
    },
    /// Toggle wireless debugging or export .mobiledevicepairing file
    Wifi {
        #[command(subcommand)]
        action: WifiCmd,
    },
    /// Stream structured Console OSLog (os_trace_relay)
    Trace {
        /// Filter by specific PID
        #[arg(long)]
        pid: Option<u32>,
        /// Substring filter across message/image/subsystem
        #[arg(long)]
        grep: Option<String>,
        /// Stop after N matching lines (0 = unlimited)
        #[arg(short = 'n', long, default_value_t = 0)]
        limit: usize,
        /// List active PIDs instead of streaming logs
        #[arg(long)]
        pids: bool,
    },
    /// Observe or post Darwin notifications (notification_proxy)
    Notify {
        #[command(subcommand)]
        action: NotifyCmd,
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

#[derive(Subcommand)]
enum DdiCmd {
    /// List mounted disk images
    List,
    /// Mount a classic Developer Disk Image (iOS <= 16)
    Mount { dmg: String, signature: String },
    /// Mount a Personalized Developer Disk Image (iOS 17+) via TSS
    MountPersonalized {
        dmg: String,
        trustcache: String,
        manifest: String,
    },
    /// Unmount a mounted image
    Unmount {
        #[arg(default_value = "/Developer")]
        mount_path: String,
    },
}

#[derive(Subcommand)]
enum JitCmd {
    /// Launch an app by bundle ID and enable JIT
    App { bundle_id: String },
    /// Attach to an already running PID and enable JIT
    Pid { pid: u64 },
}

#[derive(Subcommand)]
enum LocationCmd {
    /// Set simulated GPS coordinates
    Set {
        latitude: f64,
        longitude: f64,
        /// Seconds to keep iOS 17+ DVT tunnel alive (0 = exit immediately)
        #[arg(long, default_value_t = 0)]
        hold: u64,
    },
    /// Clear simulated GPS location
    Clear,
}

#[derive(Subcommand)]
enum RemoteCmd {
    /// Read target device clipboard text
    PasteboardGet,
    /// Write text to target device clipboard
    PasteboardSet { text: String },
    /// Query CoreDevice displayservice media support info
    DisplaySupport,
    /// Query active displayservice media stream status
    DisplayStatus,
    /// Stop active displayservice media stream
    DisplayStop,
    /// Stream Annex-B HEVC video from target display to a local file
    DisplayStream {
        /// Output .h265 file path (use "-" to discard frames and only print stats)
        out: String,
        /// Display ID to mirror (default: 1 = primary display)
        #[arg(long, default_value_t = 1)]
        display_id: i64,
        /// Stop automatically after N seconds (0 = stream until Ctrl-C)
        #[arg(short = 't', long, default_value_t = 5)]
        seconds: u64,
    },
    /// Pair with an iOS/iPadOS device over USB to create a remote_pairing file for Wi-Fi/Tailscale
    PairUsb {
        /// Output path for the remote pairing file
        pairing_file: String,
    },
    /// Stream Annex-B HEVC video over TCP/IP (Wi-Fi LAN or Tailscale) via remote_pairing
    DisplayStreamRemote {
        /// Target IP address (e.g. 192.168.2.32 or Tailscale 100.x.y.z)
        host: String,
        /// Target _remotepairing._tcp port (typically 49152)
        #[arg(long, default_value_t = 49152)]
        port: u16,
        /// Path to remote pairing record file (created on first pair)
        #[arg(long)]
        pairing_file: String,
        /// Output .h265 file path (use "-" to discard frames and only print stats)
        out: String,
        /// Display ID to mirror (default: 1 = primary display)
        #[arg(long, default_value_t = 1)]
        display_id: i64,
        /// Stop automatically after N seconds (0 = stream until Ctrl-C)
        #[arg(short = 't', long, default_value_t = 5)]
        seconds: u64,
    },
    /// Send a synthetic HID tap (requires active displayservice stream)
    Tap { x: u16, y: u16 },
    /// Send a synthetic HID drag gesture
    Drag {
        x1: u16,
        y1: u16,
        x2: u16,
        y2: u16,
        #[arg(long, default_value_t = 10)]
        steps: u32,
        #[arg(long, default_value_t = 250)]
        duration_ms: u64,
    },
}

#[derive(Subcommand)]
enum RecoveryCmd {
    /// Put a paired normal-mode device into Recovery mode
    Enter,
    /// Query Recovery / DFU device info (ECID, CPID, BDID, mode) over raw USB
    Info,
    /// Set auto-boot=true and reboot a Recovery-mode device back to iOS
    Exit,
    /// Send a raw iBoot command to a Recovery-mode device
    Cmd { command: String },
}

#[derive(Subcommand)]
enum PsCmd {
    /// List running processes
    List,
    /// Launch an app by bundle ID
    Launch {
        bundle_id: String,
        /// Kill existing instance before launching
        #[arg(long)]
        kill_existing: bool,
    },
    /// Kill a running process by PID
    Kill { pid: u64 },
}

#[derive(Subcommand)]
enum WifiCmd {
    /// Enable wireless debugging / Wi-Fi connections via lockdownd
    Enable,
    /// Disable wireless debugging / Wi-Fi connections via lockdownd
    Disable,
    /// Export .mobiledevicepairing plist for SideStore / StikDebug / Feather
    ExportPairing { output: String },
}

#[derive(Subcommand)]
enum NotifyCmd {
    /// Observe Darwin notifications (defaults to common app/lock/sync events)
    Watch {
        /// Notification names to observe (empty = default set)
        names: Vec<String>,
        /// Stop after N events (0 = unlimited)
        #[arg(short = 'n', long, default_value_t = 0)]
        limit: usize,
    },
    /// Post a Darwin notification to the device
    Post { name: String },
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
            Command::Ddi { action } => match action {
                DdiCmd::List => {
                    let items = ddi_list(udid).await?;
                    println!("{}", serde_json::to_string_pretty(&items)?);
                }
                DdiCmd::Mount { dmg, signature } => {
                    ddi_mount_developer(udid, &dmg, &signature).await?;
                    println!("OK");
                }
                DdiCmd::MountPersonalized {
                    dmg,
                    trustcache,
                    manifest,
                } => {
                    ddi_mount_personalized(udid, &dmg, &trustcache, &manifest).await?;
                    println!("OK");
                }
                DdiCmd::Unmount { mount_path } => {
                    ddi_unmount(udid, &mount_path).await?;
                    println!("OK");
                }
            },
            Command::Jit { action } => {
                let res = match action {
                    JitCmd::App { bundle_id } => jit_enable_app(udid, &bundle_id).await?,
                    JitCmd::Pid { pid } => jit_enable_pid(udid, pid).await?,
                };
                if cli.json {
                    println!("{}", serde_json::to_string_pretty(&res)?);
                } else {
                    println!("JIT enabled for PID {}", res.pid);
                }
            }
            Command::Location { action } => match action {
                LocationCmd::Set {
                    latitude,
                    longitude,
                    hold,
                } => {
                    let h = if hold > 0 { Some(hold) } else { None };
                    let res = location_set(udid, latitude, longitude, h).await?;
                    if cli.json {
                        println!("{}", serde_json::to_string_pretty(&res)?);
                    } else {
                        println!("Location set ({}): {}, {}", res.mode, latitude, longitude);
                    }
                }
                LocationCmd::Clear => {
                    let res = location_clear(udid).await?;
                    if cli.json {
                        println!("{}", serde_json::to_string_pretty(&res)?);
                    } else {
                        println!("Location cleared ({})", res.mode);
                    }
                }
            },
            Command::Remote { action } => match action {
                RemoteCmd::PasteboardGet => {
                    let pb = pasteboard_get_text(udid).await?;
                    if cli.json {
                        println!("{}", serde_json::to_string_pretty(&pb)?);
                    } else {
                        println!("{}", pb.text.unwrap_or_default());
                    }
                }
                RemoteCmd::PasteboardSet { text } => {
                    pasteboard_set_text(udid, &text).await?;
                    println!("OK");
                }
                RemoteCmd::DisplaySupport => {
                    let info = display_support_info(udid).await?;
                    println!("{}", serde_json::to_string_pretty(&info)?);
                }
                RemoteCmd::DisplayStatus => {
                    let st = display_status(udid).await?;
                    println!("{}", serde_json::to_string_pretty(&st)?);
                }
                RemoteCmd::DisplayStop => {
                    display_stop(udid).await?;
                    println!("OK");
                }
                RemoteCmd::DisplayStream {
                    out,
                    display_id,
                    seconds,
                } => {
                    use std::io::Write;
                    let mut file = if out == "-" {
                        None
                    } else {
                        Some(std::fs::File::create(&out)?)
                    };
                    let max_dur = if seconds == 0 {
                        None
                    } else {
                        Some(std::time::Duration::from_secs(seconds))
                    };
                    let stats = display_stream_hevc(udid, display_id, max_dur, |chunk| {
                        if let Some(ref mut f) = file {
                            if f.write_all(chunk).is_err() {
                                return false;
                            }
                        }
                        true
                    })
                    .await?;
                    if cli.json {
                        println!("{}", serde_json::to_string_pretty(&stats)?);
                    } else {
                        println!(
                            "rtp={} rtcp={} chunks={} bytes={} sps_pps={}",
                            stats.rtp_packets,
                            stats.rtcp_packets,
                            stats.hevc_chunks,
                            stats.hevc_bytes,
                            stats.has_parameter_sets
                        );
                    }
                }
                RemoteCmd::PairUsb { pairing_file } => {
                    remote_pair_usb(udid, &pairing_file, "iMirror").await?;
                    println!("OK");
                }
                RemoteCmd::DisplayStreamRemote {
                    host,
                    port,
                    pairing_file,
                    out,
                    display_id,
                    seconds,
                } => {
                    use std::io::Write;
                    let mut file = if out == "-" {
                        None
                    } else {
                        Some(std::fs::File::create(&out)?)
                    };
                    let max_dur = if seconds == 0 {
                        None
                    } else {
                        Some(std::time::Duration::from_secs(seconds))
                    };
                    let stats = display_stream_hevc_remote(
                        &host,
                        port,
                        &pairing_file,
                        display_id,
                        max_dur,
                        |chunk| {
                            if let Some(ref mut f) = file {
                                if f.write_all(chunk).is_err() {
                                    return false;
                                }
                            }
                            true
                        },
                    )
                    .await?;
                    if cli.json {
                        println!("{}", serde_json::to_string_pretty(&stats)?);
                    } else {
                        println!(
                            "rtp={} rtcp={} chunks={} bytes={} sps_pps={}",
                            stats.rtp_packets,
                            stats.rtcp_packets,
                            stats.hevc_chunks,
                            stats.hevc_bytes,
                            stats.has_parameter_sets
                        );
                    }
                }
                RemoteCmd::Tap { x, y } => {
                    hid_tap(udid, x, y).await?;
                    println!("OK");
                }
                RemoteCmd::Drag {
                    x1,
                    y1,
                    x2,
                    y2,
                    steps,
                    duration_ms,
                } => {
                    hid_drag(udid, x1, y1, x2, y2, steps, duration_ms).await?;
                    println!("OK");
                }
            },
            Command::Recovery { action } => match action {
                RecoveryCmd::Enter => {
                    enter_recovery(udid).await?;
                    println!("OK");
                }
                RecoveryCmd::Info => {
                    let info = recovery_info().await?;
                    if cli.json {
                        println!("{}", serde_json::to_string_pretty(&info)?);
                    } else {
                        println!("Mode: {}", info.mode);
                        if let Some(ecid) = info.ecid {
                            println!("ECID: 0x{ecid:X}");
                        }
                        if let Some(cpid) = info.cpid {
                            println!("CPID: 0x{cpid:X}");
                        }
                        if let Some(bdid) = info.bdid {
                            println!("BDID: 0x{bdid:X}");
                        }
                    }
                }
                RecoveryCmd::Exit => {
                    exit_recovery().await?;
                    println!("OK");
                }
                RecoveryCmd::Cmd { command } => {
                    recovery_command(&command).await?;
                    println!("OK");
                }
            },
            Command::Ps { action } => match action {
                PsCmd::List => {
                    let procs = ps_list(udid).await?;
                    if cli.json {
                        println!("{}", serde_json::to_string_pretty(&procs)?);
                    } else {
                        for p in procs {
                            let tag = if p.is_application { "[app]" } else { "     " };
                            println!("{:>6}  {}  {}", p.pid, tag, p.name);
                        }
                    }
                }
                PsCmd::Launch {
                    bundle_id,
                    kill_existing,
                } => {
                    let res = ps_launch(udid, &bundle_id, kill_existing).await?;
                    if cli.json {
                        println!("{}", serde_json::to_string_pretty(&res)?);
                    } else {
                        println!("Launched {} (PID {})", res.bundle_id, res.pid);
                    }
                }
                PsCmd::Kill { pid } => {
                    ps_kill(udid, pid).await?;
                    println!("OK");
                }
            },
            Command::Sysmon { interval_ms, count } => {
                let samples = sysmon_sample(udid, interval_ms, count).await?;
                println!("{}", serde_json::to_string_pretty(&samples)?);
            }
            Command::Screenshot { output } => {
                let n = save_screenshot(udid, &output).await?;
                println!("Saved {n} bytes -> {output}");
            }
            Command::Wifi { action } => match action {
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
                    if cli.json {
                        println!("{}", serde_json::to_string_pretty(&list)?);
                    } else {
                        for p in list {
                            println!("{p}");
                        }
                    }
                } else {
                    stream_trace(udid, pid, grep.as_deref(), limit, |entry| {
                        if cli.json {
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
        }
        Ok(())
    }
    .await;

    if let Err(e) = res {
        eprintln!("idevice-tools: {e}");
        std::process::exit(1);
    }
}
