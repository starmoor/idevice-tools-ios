use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(
    name = "idevice-tools",
    version,
    about = "iOS/iPadOS device management CLI for jailbroken iOS"
)]
pub(crate) struct Cli {
    /// Target device UDID (defaults to first USB device)
    #[arg(short = 'u', long, global = true)]
    pub(crate) udid: Option<String>,

    /// Saved wireless device alias, UDID, or name from `wifi setup` / `wifi list`
    #[arg(short = 't', long, global = true)]
    pub(crate) target: Option<String>,

    /// Connect to a device wirelessly over TCP/IP (Wi-Fi LAN or Tailscale; works for both RSD and direct Wi-Fi Lockdown)
    #[arg(long, global = true)]
    pub(crate) host: Option<String>,

    /// Target _remotepairing._tcp port (used with --host / --target for RSD commands)
    #[arg(long, global = true)]
    pub(crate) port: Option<u16>,

    /// Path to pairing file (optional when saved via `wifi setup`; auto-resolved by command type)
    #[arg(long, global = true)]
    pub(crate) pairing_file: Option<String>,

    /// Output structured JSON
    #[arg(long, global = true)]
    pub(crate) json: bool,

    #[command(subcommand)]
    pub(crate) cmd: Command,
}

#[derive(Subcommand)]
pub(crate) enum Command {
    /// List connected Apple devices (optionally also scan LAN via mDNS)
    Devices {
        /// Also scan local network via mDNS/Bonjour (_remotepairing._tcp & _apple-mobdev2._tcp)
        #[arg(long)]
        lan: bool,
        /// LAN scan timeout in milliseconds (used with --lan)
        #[arg(long, default_value_t = 1500)]
        timeout_ms: u64,
        /// Discovery backend: auto, dnssd, or udp (defaults to IDEVICE_TOOLS_DISCOVER_BACKEND or auto)
        #[arg(long)]
        backend: Option<String>,
    },
    /// Discover Apple devices on the local network via mDNS/Bonjour (no usbmuxd required)
    Discover {
        /// Scan timeout in milliseconds
        #[arg(long, default_value_t = 1500)]
        timeout_ms: u64,
        /// Discovery backend: auto, dnssd, or udp (defaults to IDEVICE_TOOLS_DISCOVER_BACKEND or auto)
        #[arg(long)]
        backend: Option<String>,
    },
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
pub(crate) enum InfoCmd {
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
pub(crate) enum DiagCmd {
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
pub(crate) enum FsCmd {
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
pub(crate) enum AppCmd {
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
pub(crate) enum CrashCmd {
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
pub(crate) enum SbCmd {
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
pub(crate) enum PowerCmd {
    Restart,
    Shutdown,
    Sleep,
    Recovery,
}

#[derive(Subcommand)]
pub(crate) enum DevmodeCmd {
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
pub(crate) enum DdiCmd {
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
pub(crate) enum JitCmd {
    /// Launch an app by bundle ID and enable JIT
    App { bundle_id: String },
    /// Attach to an already running PID and enable JIT
    Pid { pid: u64 },
}

#[derive(Subcommand)]
pub(crate) enum LocationCmd {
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
pub(crate) enum RemoteCmd {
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
        #[arg(short = 's', long, default_value_t = 5)]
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
        #[arg(short = 's', long, default_value_t = 5)]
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
pub(crate) enum RecoveryCmd {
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
pub(crate) enum PsCmd {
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
pub(crate) enum WifiCmd {
    /// One-shot USB setup: enable Wi-Fi debug, export Lockdown pairing & remote_pairing into local store
    Setup {
        /// Optional friendly alias (e.g. ipad, test-iphone)
        #[arg(long)]
        alias: Option<String>,
        /// Optional known IP / Tailscale address to save with this device
        #[arg(long)]
        host: Option<String>,
    },
    /// List saved wireless devices in the local store
    List,
    /// Save or update the IP / Tailscale address (and optional RSD port) for a stored wireless device
    SetHost {
        /// Saved alias, UDID, or device name
        device: String,
        /// IPv4 / IPv6 / Tailscale address
        host: String,
        /// Optional _remotepairing._tcp port (default: keep existing or 49152)
        #[arg(long)]
        port: Option<u16>,
    },
    /// Remove a saved wireless device and its managed pairing files from the local store
    Forget {
        /// Saved alias, UDID, or host IP
        device: String,
    },
    /// Enable wireless debugging / Wi-Fi connections via lockdownd
    Enable,
    /// Disable wireless debugging / Wi-Fi connections via lockdownd
    Disable,
    /// Export .mobiledevicepairing plist for SideStore / StikDebug / Feather
    ExportPairing { output: String },
}

#[derive(Subcommand)]
pub(crate) enum NotifyCmd {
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
