[English](#english)

# idevice-tools-ios

不用电脑，直接用一台越狱 iPhone 通过 USB 或 Wi-Fi / Tailscale 管理、验机和调试另一台 iPhone 或 iPad。同时提供 `idevice-tools` 命令行工具、静态库 `libidevicetools.a` 与 [idevice_tools.h](include/idt/idevice_tools.h)，方便直接嵌入 Swift / Objective-C / C 工程。

## 核心能力

- **有线与无线双模**：支持 USB 及免 `usbmuxd` 的 Wi-Fi / Tailscale 直连；首次 USB 执行 `wifi setup` 保存配对后，后续用 `-t <别名>` 即可自动匹配配对文件并直连。
- **无侵入局域网发现**：内置可插拔 Bonjour / mDNS 发现，默认走系统原生 DNS-SD，不占用 `5353` 端口，支持 `--backend auto|dnssd|udp` 与 `IDEVICE_TOOLS_DISCOVER_BACKEND`。
- **验机与诊断**：读取机型、序列号、激活与备份状态、磁盘用量、电池循环/健康度/功率，支持原始 Lockdown、MobileGestalt 与 IORegistry 查询。
- **文件与应用管理**：AFC / House Arrest 流式读写文件，安装或卸载 `.ipa` 与描述文件，导出 `.ips` 崩溃日志、App 图标及壁纸。
- **调试、远控与恢复**：USB 端口转发、syslog / OSLog 实时流、开发者模式与 DDI 挂载、进程管理、截屏、模拟定位、JIT、剪贴板、HEVC 投屏、HID 触控及 Recovery / DFU 控制。
- **原生嵌入**：所有查询命令支持 `--json`，底层导出 `idt_*` C 接口与 `module.modulemap`，统一支持 USB UDID 及无线 `tcp://` / `rsd://` 目标。

## 环境要求

- 越狱 iOS 设备，支持 rootless `iphoneos-arm64` 与 roothide `iphoneos-arm64e`。
- 仅 USB 模式依赖 Procursus `usbmuxd`，纯无线直连与 `discover` 无需 `usbmuxd`。
- USB-C iPhone 直连 USB-C iPad / iPhone 时，建议经带 USB-A 口的扩展坞转接，避免对端抢占 USB Host。

常用命令与构建步骤见文末 [Quick Start / 快速上手](#quick-start--快速上手) 与 [Build & Package / 构建与打包](#build--package--构建与打包)。

---

# English

Manage, inspect, and debug another iPhone or iPad directly from a jailbroken iOS host over USB or Wi-Fi / Tailscale — no Mac or PC required. Ships the `idevice-tools` CLI alongside the embeddable `libidevicetools.a` static library and [idevice_tools.h](include/idt/idevice_tools.h).

## Features

- **Wired & Wireless**: Works over USB or `usbmuxd`-free Wi-Fi / Tailscale. Run `wifi setup` once over USB to store Lockdown and RSD pairing records, then reconnect anytime with `-t <alias>`.
- **Non-intrusive LAN Discovery**: Pluggable Bonjour/mDNS scanner defaulting to Apple native DNS-SD without binding port `5353`, configurable via `--backend auto|dnssd|udp` or `IDEVICE_TOOLS_DISCOVER_BACKEND`.
- **Inspection & Diagnostics**: Hardware info, activation and backup state, storage, battery cycles/health/wattage, raw Lockdown queries, MobileGestalt, and IORegistry.
- **Files & Apps**: Streaming AFC / House Arrest file transfer, `.ipa` and provisioning profile management, crash logs, and SpringBoard icons/wallpapers.
- **Debugging, Remote & Recovery**: USB port forwarding, live syslog/OSLog, Developer Mode and DDI mounting, DVT process/sysmon/screenshot/location/JIT, CoreDevice pasteboard/HEVC display stream/HID input, and Recovery/DFU controls.
- **Native Embedding**: `--json` output across queries plus a stable `idt_*` C ABI with `module.modulemap` supporting USB UDIDs and wireless `tcp://` / `rsd://` targets.

## Requirements

- Jailbroken iOS host supporting rootless `iphoneos-arm64` or roothide `iphoneos-arm64e`.
- Procursus `usbmuxd` is required for USB only; direct wireless connections and `discover` work without it.
- For USB-C to USB-C connections between two iOS/iPadOS devices, connect through a USB-C hub's USB-A port to avoid `DR_SWAP` role conflicts.

See [Quick Start / 快速上手](#quick-start--快速上手) and [Build & Package / 构建与打包](#build--package--构建与打包) below.

---

## Quick Start / 快速上手

```bash
# Discover & pair
idevice-tools devices --lan
idevice-tools discover --backend dnssd --json
idevice-tools pair

# One-shot USB wireless setup, then unplug and control over Wi-Fi / Tailscale
idevice-tools wifi setup --alias ipad
idevice-tools -t ipad inspect
idevice-tools -t ipad battery --json
idevice-tools -t ipad ps list
idevice-tools -t ipad screenshot ./screen.png
idevice-tools --host 192.168.2.32 fs ls /DCIM

# Files, apps, logs & port forwarding
idevice-tools fs pull /DCIM/100APPLE/IMG_0001.JPG ./IMG_0001.JPG
idevice-tools app install ./demo.ipa
idevice-tools forward 2222 22
idevice-tools syslog --grep SpringBoard -n 50
```

## Build & Package / 构建与打包

```bash
cargo test
rustup target add aarch64-apple-ios
make
make deb
```

## License / 许可证

MIT — see [LICENSE](LICENSE).
