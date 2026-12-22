[English](#english)

# idevice-tools-ios

在越狱 iPhone 上通过有线 USB 或无线 Wi-Fi / Tailscale 管理、验机和调试另一台 iPhone 或 iPad。项目同时提供 `idevice-tools` 命令行工具以及面向 Swift / Objective-C / C 应用的静态库 `libidevicetools.a` 与 [idevice_tools.h](include/idt/idevice_tools.h)，无需电脑即可完成常见设备管理操作。

## 功能概览

- **验机、诊断与原始属性查询**：读取机型、硬件平台、序列号、激活与密码状态、Wi-Fi 同步与备份状态、磁盘用量，以及电池循环次数、设计/实际最大容量、健康度、温度、电流与适配器功率；支持任意 Lockdown 域/键查询、设备改名，以及 MobileGestalt 与 IORegistry 诊断查询。
- **有线与无线双模连接**：支持 USB `usbmuxd`、免 `usbmuxd` 的 Wi-Fi Lockdown 直连以及 iOS 17+ Wi-Fi / Tailscale `remote_pairing` TLS-PSK 无线 RSD 隧道。Wi-Fi Lockdown 直连内置 `com.apple.mobile.heartbeat` 自动保活，避免 `lockdownd` 断开服务连接。
- **本地设备库与可插拔局域网发现**：`wifi setup` 一次 USB 连接即可完成无线调试开启、Lockdown 与 RSD 双配对文件导出以及设备库保存，后续只需 `-t <别名>` 或 `--host <ip>` 即可自动匹配配对文件。`discover` 与 `devices --lan` 支持可插拔后端 `--backend auto|dnssd|udp` 与环境变量 `IDEVICE_TOOLS_DISCOVER_BACKEND`，苹果平台默认通过系统原生 `dns_sd.h` 查询 `mDNSResponder`，不可用时自动回退至纯 Rust 临时端口 UDP mDNS，不占用 `5353` 端口。
- **文件、应用与系统资源**：通过 AFC 或 House Arrest 浏览、查看属性、流式上传/下载、重命名、新建和删除媒体目录或 App 共享文档与容器；列出已装应用与描述文件并流式安装/卸载 `.ipa`；导出 `.ips` 崩溃日志、App PNG 图标、壁纸预览、屏幕方向与桌面图标布局。
- **调试、远控与恢复控制**：支持 USB TCP 端口转发、syslog / OSLog 实时流、Darwin 通知、电源与开发者模式控制、Developer Disk Image 挂载、DVT 进程管理/系统监控/截屏/模拟定位/JIT 启用、CoreDevice 剪贴板/HEVC 投屏/HID 触控，以及 Recovery / DFU 查询与退出。
- **原生 App 集成**：所有查询命令支持 `--json`；底层导出 `idt_*` C 接口与 `module.modulemap`，所有接收 `udid` 的 C 接口均原生支持 `tcp://` 与 `rsd://` 无线目标 URI。

## 环境要求

- 越狱 iOS 设备，支持 rootless `iphoneos-arm64` 与 roothide `iphoneos-arm64e`。
- 有线 USB 或 usbmuxd 模式需要 Procursus `usbmuxd`，工具会自动探测标准路径、rootless `/var/jb` 及 roothide `.jbroot-*` 下的 socket；纯无线直连与 `discover` 无需 `usbmuxd`。
- USB-C iPhone 连接另一台 USB-C iPad / iPhone 时，建议通过带 USB-A 口的扩展坞连接，避免对端设备抢占 USB Host 角色。

常用命令与构建打包说明见文末 [CLI Usage / 常用命令](#cli-usage--常用命令) 与 [Build, Test & Package / 构建、测试与打包](#build-test--package--构建测试与打包)。

---

# English

Manage, inspect, and debug another iPhone or iPad over wired USB or wireless Wi-Fi / Tailscale from a jailbroken iOS host. Ships the unified `idevice-tools` CLI alongside the embeddable static library `libidevicetools.a`, [idevice_tools.h](include/idt/idevice_tools.h), and `module.modulemap` for Swift, Objective-C, and C apps.

## Features

- **Inspection, Diagnostics & Raw Lockdown**: Read hardware model, platform, serial, activation/passcode/sync/backup state, storage usage, and battery health metrics including cycle count, design/nominal/raw capacity, temperature, current, and adapter wattage. Supports arbitrary Lockdown queries, device renaming, and MobileGestalt / IORegistry queries via DiagnosticsRelay.
- **Wired & Wireless Transports**: Connect via USB `usbmuxd`, direct `usbmuxd`-free Wi-Fi Lockdown over `tcp://<ip>?pairing=<path>`, or iOS 17+ Wi-Fi / Tailscale `remote_pairing` TLS-PSK RSD tunnels over `rsd://<host>[:<port>]?pairing=<path>`. Direct Wi-Fi Lockdown automatically maintains a `com.apple.mobile.heartbeat` Marco/Polo session so `lockdownd` keeps service sockets open.
- **Local Device Store & Pluggable LAN Discovery**: One-shot `wifi setup` over USB enables Wi-Fi debugging, exports both Lockdown and RSD pairing files into `$IDEVICE_TOOLS_DIR` or `~/.config/idevice-tools`, and lets subsequent commands reconnect by `-t <alias>` or `--host <ip>` with automatic pairing resolution. `discover` and `devices --lan` expose pluggable backends via `--backend auto|dnssd|udp` and `IDEVICE_TOOLS_DISCOVER_BACKEND`, defaulting to Apple native `dns_sd.h` over `mDNSResponder` with automatic fallback to an ephemeral-port pure-Rust UDP mDNS scanner that never binds port `5353`.
- **Files, Apps & System Assets**: `ls`, `stat`, chunked streaming `push`/`pull`, `mv`, `mkdir`, and `rm` over AFC and House Arrest; app and provisioning profile management with streaming `.ipa` install; crash log flush/export; SpringBoard app icons, wallpaper previews, orientation, and icon layout.
- **Debugging, Remote Control & Recovery**: Built-in USB TCP port forwarding, filtered syslog and OSLog streaming, Darwin notifications, power and Developer Mode controls, Developer Disk Image mounting, DVT process/sysmon/screenshot/location/JIT controls, CoreDevice pasteboard/HEVC display streaming/HID input, and Recovery/DFU utilities.
- **Native App Integration**: Structured `--json` CLI output plus a stable `idt_*` C ABI and Clang module map. Every `udid`-taking C API accepts `tcp://` and `rsd://` wireless target URIs, alongside dedicated `idt_discover_lan_json`, `idt_remote_pair_usb`, `idt_display_stream_hevc_remote`, and `idt_wireless_*` store exports.

## Requirements

- Jailbroken iOS host supporting rootless `iphoneos-arm64` or roothide `iphoneos-arm64e`.
- Procursus `usbmuxd` running on the host for USB connections. Direct Wi-Fi Lockdown, wireless RSD, and `discover` work without `usbmuxd`; socket paths are auto-discovered across standard, rootless `/var/jb`, and roothide `.jbroot-*` layouts.
- When connecting a USB-C iPhone to another USB-C iPad or iPhone, use a USB-C hub's USB-A port to prevent the peer from reclaiming the USB Host role via `DR_SWAP`.

See [CLI Usage / 常用命令](#cli-usage--常用命令) and [Build, Test & Package / 构建、测试与打包](#build-test--package--构建测试与打包) below for commands and build steps.

---

## CLI Usage / 常用命令

```bash
# USB device list, LAN discovery, and pairing
idevice-tools devices
idevice-tools devices --lan --backend auto
idevice-tools discover --backend dnssd --json
idevice-tools pair

# One-shot USB wireless setup and local device store
idevice-tools wifi setup --alias ipad
idevice-tools wifi list
idevice-tools wifi set-host ipad 192.168.2.32
idevice-tools wifi forget ipad

# Direct wireless control over Wi-Fi LAN or Tailscale (no usbmuxd required)
idevice-tools -t ipad inspect
idevice-tools -t ipad battery --json
idevice-tools -t ipad ps list
idevice-tools -t ipad screenshot ./screen.png
idevice-tools --host 192.168.2.32 fs ls /DCIM
idevice-tools --host 100.x.y.z --pairing-file ./rp.plist jit app com.example.app

# Inspection, raw Lockdown, and DiagnosticsRelay
idevice-tools inspect
idevice-tools battery --json
idevice-tools info get -d com.apple.mobile.backup
idevice-tools diag mobilegestalt ModelNumber RegionCode

# File management (add --app <bundle-id> for shared Documents, --container for full container)
idevice-tools fs ls /DCIM
idevice-tools fs stat /Downloads/demo.zip
idevice-tools fs pull /DCIM/100APPLE/IMG_0001.JPG ./IMG_0001.JPG
idevice-tools fs mv /Downloads/a.txt /Downloads/b.txt

# Apps, provisioning profiles, crash logs, and SpringBoard assets
idevice-tools app list
idevice-tools app install ./demo.ipa
idevice-tools app profiles
idevice-tools crash flush
idevice-tools crash ls
idevice-tools sb icon com.apple.Preferences ./pref.png
idevice-tools sb wallpaper ./home.png

# Port forwarding, live logs, and power
idevice-tools forward 2222 22
idevice-tools syslog --grep SpringBoard -n 50
idevice-tools power restart
```

## Build, Test & Package / 构建、测试与打包

```bash
# Run host unit tests
cargo test

# Cross-compile for iOS (requires aarch64-apple-ios target and Theos iPhoneOS SDK)
rustup target add aarch64-apple-ios
make

# Build Debian packages (rootless + roothide)
make deb
```

## License / 许可证

MIT — see [LICENSE](LICENSE).
