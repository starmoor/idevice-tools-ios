[English](#english)

# idevice-tools-ios

在越狱 iPhone 上通过有线 USB 管理、验机和调试另一台 iPhone 或 iPad。提供统一的 `idevice-tools` 命令行工具以及面向 Swift/Objective-C/C 应用的静态库 `libidevicetools.a` 与 `idt/idevice_tools.h`，无需电脑即可完成常见设备管理操作。

## 你能用它做什么

- **验机、诊断与原始属性查询**：读取机型、硬件平台、序列号、激活与密码状态、Wi-Fi 同步与备份状态、磁盘用量，以及电池循环次数、设计/实际最大容量、健康度、温度、电流与适配器功率；支持任意 Lockdown 域/键查询、设备改名，以及 MobileGestalt 与 IORegistry 诊断查询。
- **有线 + 无线双模连接、配对托管与局域网发现**：支持 USB（`usbmuxd`）、免 `usbmuxd` 的 Wi-Fi Lockdown 直连（`--host` 或 `tcp://<ip>?pairing=<path>`）以及 iOS 17+ Wi-Fi / Tailscale `remote_pairing` TLS-PSK 无线 RSD 隧道（`--host` 或 `rsd://<host>[:<port>]?pairing=<path>`）；提供 `wifi setup` 一键完成无线开启、双配对文件导出与本地设备库保存，后续只需 `-t <别名>` 或 `--host <ip>` 即可自动匹配配对文件（缺少 IP 时自动 mDNS 局域网发现，不占 `5353` 端口）。
- **文件管理**：通过 AFC 或 House Arrest 浏览、查看属性、流式上传/下载、重命名、新建和删除目标设备媒体目录或 App 共享文档与容器目录。
- **应用与描述文件**：列出已装应用及签名/最低系统版本信息，流式安装或卸载 `.ipa`，安装、列出和删除描述文件。
- **崩溃日志与 SpringBoard 资源**：触发崩溃日志落盘并列出、导出或清理 `.ips` 日志；提取已装 App 的 PNG 图标、主屏/锁屏壁纸预览、当前屏幕方向与桌面图标布局。
- **端口转发、实时日志与电源控制**：内置类似 `iproxy` 的 USB TCP 端口转发，支持关键词过滤的实时系统日志，以及重启、关机、休眠和进入恢复模式。
- **原生 App 集成**：所有查询命令支持 `--json`；底层导出 `idt_*` C 接口并附带 `module.modulemap`，可直接嵌入 Swift/Objective-C 工程；所有接收 `udid` 的 C 接口均原生支持 `tcp://` 与 `rsd://` 无线目标 URI。

## 环境要求

- 越狱 iOS 设备，支持 rootless `iphoneos-arm64` 与 roothide `iphoneos-arm64e`。
- 已安装 Procursus 的 `usbmuxd`（仅 USB 或 usbmuxd 网络模式需要；纯无线直连与 `discover` 无需 `usbmuxd`），工具会自动探测 `/var/run/usbmuxd`、`/var/jb/var/run/usbmuxd` 及 roothide `.jbroot-*` 下的 socket 路径。
- USB-C iPhone 连接另一台 USB-C iPad/iPhone 时，建议通过带 USB-A 口的扩展坞连接，避免对端设备抢占 USB Host 角色。

## 常用命令

```bash
# 设备列表、局域网 mDNS 发现与配对
idevice-tools devices
idevice-tools devices --lan
idevice-tools discover --json
idevice-tools pair

# 无线一键初始化（首次 USB 连接：自动开启 Wi-Fi 调试、导出 Lockdown/RSD 配对文件并存入本地设备库）
idevice-tools wifi setup --alias ipad
idevice-tools wifi list
idevice-tools wifi set-host ipad 192.168.2.32
idevice-tools wifi forget ipad

# 无线直连（Wi-Fi LAN / Tailscale，无需 usbmuxd；省略 --pairing-file 时自动从设备库匹配）
# 1) 通过已保存别名直连（若未设置 IP 会自动通过 mDNS 局域网发现）
idevice-tools -t ipad inspect
idevice-tools -t ipad ps list
idevice-tools -t ipad screenshot ./screen.png
# 2) 通过 IP / Tailscale 地址直连（同样支持自动匹配或显式指定 --pairing-file）
idevice-tools --host 192.168.2.32 fs ls /DCIM
idevice-tools --host 100.x.y.z --pairing-file ./rp.plist jit app com.example.app

# 验机、电池、原始 Lockdown 与诊断查询
idevice-tools inspect
idevice-tools battery --json
idevice-tools info get -d com.apple.mobile.backup
idevice-tools diag mobilegestalt ModelNumber RegionCode

# 文件管理（加 --app <bundle-id> 访问 App 共享文档，加 --container 访问完整容器）
idevice-tools fs ls /DCIM
idevice-tools fs stat /Downloads/demo.zip
idevice-tools fs pull /DCIM/100APPLE/IMG_0001.JPG ./IMG_0001.JPG
idevice-tools fs mv /Downloads/a.txt /Downloads/b.txt

# 应用与描述文件
idevice-tools app list
idevice-tools app install ./demo.ipa
idevice-tools app profiles
idevice-tools app profile-install ./dev.mobileprovision

# 崩溃日志与 SpringBoard 资源
idevice-tools crash flush
idevice-tools crash ls
idevice-tools sb icon com.apple.Preferences ./pref.png
idevice-tools sb wallpaper ./home.png

# USB TCP 端口转发、实时日志与电源控制
idevice-tools forward 2222 22
idevice-tools syslog --grep SpringBoard -n 50
idevice-tools power restart
```

---

# English

# idevice-tools-ios

Manage, inspect, and debug another iPhone or iPad over wired USB or wireless Wi-Fi/Tailscale from a jailbroken iOS host. Ships a unified `idevice-tools` CLI alongside an embeddable static library (`libidevicetools.a`, [idevice_tools.h](include/idt/idevice_tools.h), and `module.modulemap`) for Swift, Objective-C, and C apps.

## Features

- **Inspection, Diagnostics & Raw Lockdown**: Hardware model, platform, serial, activation/passcode/sync/backup state, storage usage, and battery health metrics including cycle count, design/nominal/raw capacity, temperature, current, and adapter wattage. Supports arbitrary Lockdown queries, device renaming, and MobileGestalt / IORegistry queries via DiagnosticsRelay.
- **Wired + Wireless Connectivity, Device Store & LAN Discovery**: Connects via USB (`usbmuxd`), direct `usbmuxd`-free Wi-Fi Lockdown (`--host` or `tcp://<ip>?pairing=<path>`), or iOS 17+ Wi-Fi/Tailscale `remote_pairing` TLS-PSK RSD tunnels (`--host` or `rsd://<host>[:<port>]?pairing=<path>`). One-shot `wifi setup` enables Wi-Fi debugging, exports both Lockdown and RSD pairing files into a local device store (`$IDEVICE_TOOLS_DIR` / `~/.config/idevice-tools`), and enables alias-based reconnection (`-t <alias>`) with automatic pairing resolution and ephemeral-port mDNS/Bonjour LAN discovery (`_remotepairing._tcp` and `_apple-mobdev2._tcp`).
- **File Management**: `ls`, `stat`, chunked streaming `push`/`pull`, `mv`, `mkdir`, and `rm` over AFC and House Arrest (shared Documents or full dev-signed containers).
- **Apps & Provisioning Profiles**: List installed apps with signer and minimum OS metadata, stream-upload and install/uninstall `.ipa` packages, and list/install/remove provisioning profiles.
- **Crash Reports & SpringBoard Assets**: Flush and export `.ips` crash logs; fetch app icons and home/lock wallpaper previews as PNG, query interface orientation, and dump home screen icon layout.
- **USB Port Forwarding, Syslog & Power**: Built-in `iproxy`-style USB TCP port forwarding, filtered live syslog streaming, and restart/shutdown/sleep/Recovery controls.
- **Native App Integration**: Structured `--json` CLI output plus a stable `idt_*` C ABI and Clang module map for direct Swift/ObjC embedding. Every `udid`-taking C API also accepts `tcp://` and `rsd://` wireless target URIs, alongside dedicated `idt_discover_lan_json`, `idt_remote_pair_usb`, `idt_display_stream_hevc_remote`, and `idt_wireless_*` store exports.

## Requirements

- Jailbroken iOS host supporting rootless `iphoneos-arm64` or roothide `iphoneos-arm64e`.
- Procursus `usbmuxd` running on the host for USB/usbmuxd connections (direct Wi-Fi Lockdown, wireless RSD, and `discover` work without `usbmuxd`). Socket paths are auto-discovered across standard, rootless `/var/jb`, and roothide `.jbroot-*` layouts.
- When connecting a USB-C iPhone to another USB-C iPad/iPhone, use a USB-C hub's USB-A port to prevent the peer from reclaiming the USB Host role via `DR_SWAP`.

---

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
