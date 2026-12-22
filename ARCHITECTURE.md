# Architecture

`idevice-tools-ios` builds a single Rust crate (`idevicetools`) with two entry points: the `idevice-tools` CLI and the `libidevicetools.a` static library exposing the `idt_*` C ABI.

## Module Map

| Path | Responsibility |
| --- | --- |
| `src/conn.rs` | Transport abstraction (`IdtProvider::Usbmux` and `IdtProvider::Tcp`), `usbmuxd` socket discovery across standard/rootless/roothide paths, pairing export, Wi-Fi debug toggle, and `HeartbeatGuard` keep-alive for direct Wi-Fi Lockdown. |
| `src/tunnel.rs` | CoreDevice RSD tunnel setup over USB (`core_device_proxy` + userspace TCP stack) and over TCP/IP (`remote_pairing` TLS-PSK), plus Developer Disk Image mount/unmount. |
| `src/discover/` | Pluggable LAN mDNS/Bonjour discovery (`_remotepairing._tcp`, `_apple-mobdev2._tcp`): `mod.rs` selects `auto`/`dnssd`/`udp`, `dnssd.rs` binds Apple `libSystem` `dns_sd.h`, and `udp.rs` implements a pure-Rust ephemeral-port fallback. |
| `src/store.rs` | Local wireless device store (`$IDEVICE_TOOLS_DIR` or `~/.config/idevice-tools`): `devices.json`, managed Lockdown/RSD pairing files, alias/host lookup, and one-shot `wifi setup`. |
| `src/inspect.rs` | Device summary, battery health via `DiagnosticsRelay`, raw Lockdown get/set, MobileGestalt, and IORegistry queries. |
| `src/fs.rs`, `src/app.rs`, `src/crash.rs`, `src/springboard.rs` | Lockdown-based services: AFC/House Arrest file I/O, `installation_proxy`/`misagent` apps & profiles, crash log export, and SpringBoard icons/wallpapers/layout. |
| `src/forward.rs`, `src/syslog.rs`, `src/trace.rs`, `src/notify.rs`, `src/power.rs`, `src/devmode.rs` | USB TCP forwarding, syslog/OSLog streaming, Darwin notifications, power actions, and AMFI Developer Mode controls. |
| `src/process.rs`, `src/jit.rs`, `src/location.rs`, `src/screenshot.rs`, `src/remote.rs` | RSD/DVT and CoreDevice remote services: process list/launch/kill, sysmontap, JIT enable, GPS simulation, screenshots, pasteboard, HEVC display streaming, and synthetic HID input. |
| `src/recovery.rs` | Raw USB Recovery/DFU mode inspection, `exit`, and iBoot command dispatch. |
| `src/ffi/` | C ABI bridge (`idt_*` exports, `IdtStatus` codes, single-runtime Tokio executor): `mod.rs` core/device/inspect/power/devmode, `files_apps.rs` AFC/apps/crash/SpringBoard/syslog/trace/notify, `rsd_wireless.rs` RSD/remote/recovery/discover/store. |
| `src/bin/idevice-tools/` | CLI binary split into `main.rs` target/store/mDNS resolution, `cli.rs` Clap definitions, `handlers_core.rs` Lockdown/store/discovery handlers, and `handlers_rsd.rs` RSD/DDI/Recovery handlers. |
| `include/idt/` | Public C header `idevice_tools.h` and Clang `module.modulemap`. |
| `packaging/build-deb.sh` | Debian package builder for rootless `iphoneos-arm64` and roothide `iphoneos-arm64e`, including `ldid` entitlement signing. |

## Transport & Data Boundaries

- **Lockdown vs. RSD Routing**: Classic Lockdown services connect through `IdtProvider` in `src/conn.rs`. Direct Wi-Fi Lockdown uses `tcp://<ip>?pairing=<path>` and spawns a `HeartbeatGuard` running `com.apple.mobile.heartbeat` Marco/Polo before `StartService`, because iOS `lockdownd` closes wireless service sockets without an active heartbeat. CoreDevice/DVT services route through `RsdTarget::Usb` or `RsdTarget::Remote` in `src/tunnel.rs`.
- **Target Resolution**: Both the CLI (`-t`, `--host`, `--pairing-file`) and the C ABI (`tcp://`, `rsd://` URIs passed via `udid`) share the same transport layers without duplicating protocol logic. When a saved alias has no static IP, the CLI falls back to `discover_lan_devices` before failing.
- **Discovery Isolation**: `src/discover/dnssd.rs` talks to the system `mDNSResponder` daemon over its Unix socket so it never binds UDP port `5353`. `src/discover/udp.rs` binds an ephemeral UDP port with QU queries as a portable fallback when `dns_sd` is unavailable.
- **FFI Memory Ownership**: All `idt_*` functions catch panics at the boundary, write errors into `IdtError`, and return heap-allocated strings via `idt_string_free`.
