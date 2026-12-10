[English](#english)

# apple-tools-ios

在越狱 iPhone 上通过有线 USB 管理、验机和调试另一台 iPhone 或 iPad。提供统一的 `apple-tools` 命令行工具以及面向 Swift/Objective-C/C 应用的静态库 `libappletools.a`（C ABI），无需电脑即可完成常见设备管理操作。

## 你能用它做什么

- **设备验机与电池健康**：读取机型、地区码、序列号、激活状态、Wi-Fi/蓝牙地址、磁盘容量，以及电池循环次数、设计容量、当前最大容量、健康度百分比与温度。
- **文件管理（AFC / House Arrest）**：浏览、拉取、推送、创建和删除目标设备媒体目录（如 `/DCIM` 照片）或支持文件共享的 App 文档目录。
- **应用与描述文件管理**：列出已装应用、安装/卸载 `.ipa`、查看已安装的描述文件与过期时间。
- **实时日志与电源控制**：按关键词实时过滤设备系统日志，执行重启、关机、休眠或进入恢复模式。
- **结构化接口（面向 App 集成）**：所有查询命令支持 `--json`；底层以单一头文件 [apple_tools.h](include/apt/apple_tools.h) + `libappletools.a` 导出 `apt_*` C 接口，可直接嵌入原生 iOS 应用。

## 环境要求

- 越狱 iOS 设备（支持 rootless `iphoneos-arm64` 与 roothide `iphoneos-arm64e`）。
- 已安装 Procursus 的 `usbmuxd`（`apple-tools` 会自动探测 `/var/run/usbmuxd`、`/var/jb/var/run/usbmuxd` 以及 roothide `.jbroot-*` 下的 socket 路径）。
- 若使用 USB-C iPhone 连接另一台 USB-C iPad/iPhone，建议通过带 USB-A 口的扩展坞连接，避免对端设备反向抢占 USB Host 角色。

## 快速上手

```bash
# 查看已连接设备
apple-tools devices

# 信任配对（对端解锁并点击「信任」）
apple-tools pair

# 完整验机与电池报告（加 --json 输出结构化数据）
apple-tools inspect
apple-tools battery --json

# 浏览与拉取文件（加 --app <bundle-id> 访问 App 共享文档）
apple-tools fs ls /DCIM
apple-tools fs pull /DCIM/100APPLE/IMG_0001.JPG ./IMG_0001.JPG

# 应用与描述文件
apple-tools app list
apple-tools app install ./demo.ipa
apple-tools app profiles

# 实时日志过滤
apple-tools syslog --grep SpringBoard -n 50

# 电源与恢复模式
apple-tools power restart
apple-tools power recovery
```

---

# English

# apple-tools-ios

Manage, inspect, and debug another iPhone or iPad over wired USB from a jailbroken iOS host. Ships both a unified `apple-tools` CLI and an embeddable C-ABI static library (`libappletools.a` + `apt/apple_tools.h`) for Swift/Objective-C/C apps.

## Features

- **Device Inspection & Battery Health**: Hardware model, region, serial, activation state, Wi-Fi/BT MACs, storage usage, plus battery cycle count, design/nominal/raw max capacity, health percentage, temperature, and voltage.
- **File Transfer (AFC & House Arrest)**: `ls`, `pull`, `push`, `mkdir`, and `rm` against device media directories (such as `/DCIM`) or an app's shared Documents container.
- **App & Profile Management**: List installed apps, install/uninstall `.ipa` packages, and inspect installed provisioning profiles.
- **Live Syslog & Power Controls**: Filter live device syslog streams, and trigger restart, shutdown, sleep, or Recovery mode.
- **Embeddable C ABI**: Every query command supports `--json`, and [apple_tools.h](include/apt/apple_tools.h) exposes a stable `apt_*` C interface for native iOS apps.

## Requirements

- Jailbroken iOS host (rootless `iphoneos-arm64` or roothide `iphoneos-arm64e`).
- Procursus `usbmuxd` running on the host (socket path is auto-discovered across standard, rootless `/var/jb`, and roothide `.jbroot-*` layouts).
- When connecting a USB-C iPhone to another USB-C iPad/iPhone, use a USB-C hub's USB-A port to prevent the peer from reclaiming the USB Host role via `DR_SWAP`.

---

## Build & Package / 构建与打包

```bash
# Requires Rust toolchain with aarch64-apple-ios target and Theos iPhoneOS SDK
rustup target add aarch64-apple-ios

# Build CLI + libappletools.a
make

# Build Debian packages (rootless + roothide)
make deb
```

## License / 许可证

MIT — see [LICENSE](LICENSE).
