use appletools::app::{app_install, app_list, app_uninstall, list_profiles};
use appletools::conn::{list_devices, pair_device, unpair_device};
use appletools::fs::{fs_ls, fs_mkdir, fs_pull, fs_push, fs_rm};
use appletools::inspect::{battery_report, inspect_device};
use appletools::power::{run_power_action, PowerAction};
use appletools::syslog::stream_syslog;
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "apple-tools", version, about = "Apple device management CLI for jailbroken iOS")]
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
    /// File management over AFC / House Arrest
    Fs {
        /// Access an app's shared Documents via House Arrest
        #[arg(long)]
        app: Option<String>,
        #[command(subcommand)]
        action: FsCmd,
    },
    /// Application and provisioning profile management
    App {
        #[command(subcommand)]
        action: AppCmd,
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
}

#[derive(Subcommand)]
enum FsCmd {
    Ls {
        #[arg(default_value = "/")]
        path: String,
    },
    Pull {
        remote: String,
        local: String,
    },
    Push {
        local: String,
        remote: String,
    },
    Mkdir {
        path: String,
    },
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
}

#[derive(Subcommand)]
enum PowerCmd {
    Restart,
    Shutdown,
    Sleep,
    Recovery,
}

fn fmt_gb(bytes: Option<u64>) -> String {
    match bytes {
        Some(b) => format!("{:.1} GB", (b as f64) / 1_000_000_000.0),
        None => "-".into(),
    }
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
                    println!("Device:       {} ({})",
                        rep.device_name.as_deref().unwrap_or("-"),
                        rep.product_type.as_deref().unwrap_or("-"));
                    println!("UDID:         {}", rep.udid);
                    println!("Model:        {} {} ({})",
                        rep.model_number.as_deref().unwrap_or("-"),
                        rep.region_info.as_deref().unwrap_or(""),
                        rep.hardware_model.as_deref().unwrap_or("-"));
                    println!("Serial:       {}", rep.serial_number.as_deref().unwrap_or("-"));
                    println!("OS Version:   {} ({})",
                        rep.product_version.as_deref().unwrap_or("-"),
                        rep.build_version.as_deref().unwrap_or("-"));
                    println!("Activation:   {} (paired: {})",
                        rep.activation_state.as_deref().unwrap_or("-"),
                        rep.paired);
                    println!("Wi-Fi / BT:   {} / {}",
                        rep.wifi_address.as_deref().unwrap_or("-"),
                        rep.bluetooth_address.as_deref().unwrap_or("-"));
                    println!("Storage:      {} available / {} total",
                        fmt_gb(rep.disk.available_data_bytes),
                        fmt_gb(rep.disk.total_disk_bytes));
                    println!("Battery:      {}%  cycles={}  health={}%  ({}/{} mAh)",
                        rep.battery.current_capacity.map(|v| v.to_string()).unwrap_or("-".into()),
                        rep.battery.cycle_count.map(|v| v.to_string()).unwrap_or("-".into()),
                        rep.battery.health_percent.map(|v| format!("{v:.1}")).unwrap_or("-".into()),
                        rep.battery.nominal_charge_capacity_mah.map(|v| v.to_string()).unwrap_or("-".into()),
                        rep.battery.design_capacity_mah.map(|v| v.to_string()).unwrap_or("-".into()),
                    );
                }
            }
            Command::Battery => {
                let rep = battery_report(udid).await?;
                if cli.json {
                    println!("{}", serde_json::to_string_pretty(&rep)?);
                } else {
                    println!("Level:        {}%", rep.current_capacity.map(|v| v.to_string()).unwrap_or("-".into()));
                    println!("Charging:     {}", rep.is_charging.map(|v| v.to_string()).unwrap_or("-".into()));
                    println!("Cycles:       {}", rep.cycle_count.map(|v| v.to_string()).unwrap_or("-".into()));
                    println!("Design:       {} mAh", rep.design_capacity_mah.map(|v| v.to_string()).unwrap_or("-".into()));
                    println!("Nominal Max:  {} mAh", rep.nominal_charge_capacity_mah.map(|v| v.to_string()).unwrap_or("-".into()));
                    println!("Raw Max:      {} mAh", rep.raw_max_capacity_mah.map(|v| v.to_string()).unwrap_or("-".into()));
                    println!("Health:       {}%", rep.health_percent.map(|v| format!("{v:.1}")).unwrap_or("-".into()));
                    println!("Temperature:  {} C", rep.temperature_c.map(|v| format!("{v:.1}")).unwrap_or("-".into()));
                    println!("Voltage:      {} mV", rep.voltage_mv.map(|v| v.to_string()).unwrap_or("-".into()));
                }
            }
            Command::Fs { app, action } => {
                let app_id = app.as_deref();
                match action {
                    FsCmd::Ls { path } => {
                        let entries = fs_ls(udid, app_id, &path).await?;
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
                        let n = fs_pull(udid, app_id, &remote, &local).await?;
                        println!("Pulled {n} bytes -> {local}");
                    }
                    FsCmd::Push { local, remote } => {
                        let n = fs_push(udid, app_id, &local, &remote).await?;
                        println!("Pushed {n} bytes -> {remote}");
                    }
                    FsCmd::Mkdir { path } => {
                        fs_mkdir(udid, app_id, &path).await?;
                        println!("Created {path}");
                    }
                    FsCmd::Rm { path, recursive } => {
                        fs_rm(udid, app_id, &path, recursive).await?;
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
                            println!("{}  {}  ({})  exp={}", p.uuid, p.name, p.team_name, p.expiration_date);
                        }
                    }
                }
            },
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
        }
        Ok(())
    }
    .await;

    if let Err(e) = res {
        eprintln!("apple-tools: {e}");
        std::process::exit(1);
    }
}
