use std::ffi::{c_int, c_uchar, c_uint, c_void, CString};
use std::path::Path;

use idevice::restore::recovery::{ControlSetup, DeviceInfo, RecoveryDevice, RecoveryFuture, RecoveryTransport};
use idevice::IdeviceError;
use serde::Serialize;

use crate::error::{IdtError, IdtResult};
use crate::power::{run_power_action, PowerAction};

const APPLE_VID: u16 = 0x05AC;
const RECOVERY_PIDS: [u16; 4] = [
    0x1281, // Recovery Mode (iBoot)
    0x1227, // DFU Mode
    0x1222, // WTF Mode
    0x1282, // Recovery Mode (alternative)
];

#[derive(Debug, Clone, Serialize)]
pub struct RecoveryInfo {
    pub mode: String,
    pub cpid: Option<u64>,
    pub bdid: Option<u64>,
    pub ecid: Option<u64>,
    pub srtg: Option<String>,
}

impl RecoveryInfo {
    fn from_device(dev: &RecoveryDevice) -> Self {
        let info: &DeviceInfo = dev.info();
        Self {
            mode: format!("{:?}", dev.mode()),
            cpid: info.cpid,
            bdid: info.bdid,
            ecid: info.ecid,
            srtg: info.srtg.clone(),
        }
    }
}

#[repr(C)]
struct LibusbDeviceDescriptor {
    b_length: u8,
    b_descriptor_type: u8,
    bcd_usb: u16,
    b_device_class: u8,
    b_device_sub_class: u8,
    b_device_protocol: u8,
    b_max_packet_size0: u8,
    id_vendor: u16,
    id_product: u16,
    bcd_device: u16,
    i_manufacturer: u8,
    i_product: u8,
    i_serial_number: u8,
    b_num_configurations: u8,
}

type LibusbInitFn = unsafe extern "C" fn(*mut *mut c_void) -> c_int;
type LibusbExitFn = unsafe extern "C" fn(*mut c_void);
type LibusbGetDeviceListFn = unsafe extern "C" fn(*mut c_void, *mut *mut *mut c_void) -> isize;
type LibusbFreeDeviceListFn = unsafe extern "C" fn(*mut *mut c_void, c_int);
type LibusbGetDeviceDescFn = unsafe extern "C" fn(*mut c_void, *mut LibusbDeviceDescriptor) -> c_int;
type LibusbOpenFn = unsafe extern "C" fn(*mut c_void, *mut *mut c_void) -> c_int;
type LibusbCloseFn = unsafe extern "C" fn(*mut c_void);
type LibusbClaimInterfaceFn = unsafe extern "C" fn(*mut c_void, c_int) -> c_int;
type LibusbReleaseInterfaceFn = unsafe extern "C" fn(*mut c_void, c_int) -> c_int;
type LibusbSetConfigFn = unsafe extern "C" fn(*mut c_void, c_int) -> c_int;
type LibusbSetAltSettingFn = unsafe extern "C" fn(*mut c_void, c_int, c_int) -> c_int;
type LibusbResetDeviceFn = unsafe extern "C" fn(*mut c_void) -> c_int;
type LibusbGetStringDescAsciiFn = unsafe extern "C" fn(*mut c_void, u8, *mut c_uchar, c_int) -> c_int;
type LibusbControlTransferFn = unsafe extern "C" fn(*mut c_void, u8, u8, u16, u16, *mut c_uchar, u16, c_uint) -> c_int;
type LibusbBulkTransferFn = unsafe extern "C" fn(*mut c_void, c_uchar, *mut c_uchar, c_int, *mut c_int, c_uint) -> c_int;

struct LibusbApi {
    _dl: *mut c_void,
    init: LibusbInitFn,
    exit: LibusbExitFn,
    get_device_list: LibusbGetDeviceListFn,
    free_device_list: LibusbFreeDeviceListFn,
    get_device_descriptor: LibusbGetDeviceDescFn,
    open: LibusbOpenFn,
    close: LibusbCloseFn,
    claim_interface: LibusbClaimInterfaceFn,
    release_interface: LibusbReleaseInterfaceFn,
    set_configuration: LibusbSetConfigFn,
    set_interface_alt_setting: LibusbSetAltSettingFn,
    reset_device: LibusbResetDeviceFn,
    get_string_descriptor_ascii: LibusbGetStringDescAsciiFn,
    control_transfer: LibusbControlTransferFn,
    bulk_transfer: LibusbBulkTransferFn,
}

unsafe impl Send for LibusbApi {}
unsafe impl Sync for LibusbApi {}

fn discover_libusb_paths() -> Vec<String> {
    let mut paths = Vec::new();
    if let Ok(p) = std::env::var("IDT_LIBUSB_PATH") {
        if !p.is_empty() {
            paths.push(p);
        }
    }
    for base in [
        "/private/var/mobile/Containers/Shared/AppGroup",
        "/private/var/containers/Bundle/Application",
    ] {
        if let Ok(entries) = std::fs::read_dir(base) {
            for entry in entries.flatten() {
                let name = entry.file_name();
                if name.to_string_lossy().starts_with(".jbroot-") {
                    for rel in ["usr/lib/libusb-1.0.0.dylib", "usr/lib/libusb-1.0.dylib"] {
                        let cand = entry.path().join(rel);
                        if cand.exists() {
                            paths.push(cand.to_string_lossy().into_owned());
                        }
                    }
                }
            }
        }
    }
    for p in [
        "/var/jb/usr/lib/libusb-1.0.0.dylib",
        "/var/jb/usr/lib/libusb-1.0.dylib",
        "/usr/lib/libusb-1.0.0.dylib",
        "/opt/homebrew/lib/libusb-1.0.dylib",
        "/usr/local/lib/libusb-1.0.dylib",
        "libusb-1.0.0.dylib",
        "libusb-1.0.dylib",
    ] {
        if p.starts_with('/') && !Path::new(p).exists() {
            continue;
        }
        paths.push(p.to_string());
    }
    paths
}

unsafe fn load_sym<T>(dl: *mut c_void, name: &str) -> IdtResult<T> {
    let cname = CString::new(name).map_err(|_| IdtError::Internal("invalid symbol name".into()))?;
    let ptr = libc::dlsym(dl, cname.as_ptr());
    if ptr.is_null() {
        return Err(IdtError::Internal(format!("libusb missing symbol {name}")));
    }
    Ok(std::mem::transmute_copy(&ptr))
}

impl LibusbApi {
    fn load() -> IdtResult<Self> {
        let mut dl: *mut c_void = std::ptr::null_mut();
        for p in discover_libusb_paths() {
            if let Ok(cp) = CString::new(p) {
                let h = unsafe { libc::dlopen(cp.as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL) };
                if !h.is_null() {
                    dl = h;
                    break;
                }
            }
        }
        if dl.is_null() {
            return Err(IdtError::Internal(
                "libusb-1.0.0.dylib not found (install Procursus libusb-1.0-0 or set IDT_LIBUSB_PATH)".into(),
            ));
        }
        unsafe {
            Ok(Self {
                _dl: dl,
                init: load_sym(dl, "libusb_init")?,
                exit: load_sym(dl, "libusb_exit")?,
                get_device_list: load_sym(dl, "libusb_get_device_list")?,
                free_device_list: load_sym(dl, "libusb_free_device_list")?,
                get_device_descriptor: load_sym(dl, "libusb_get_device_descriptor")?,
                open: load_sym(dl, "libusb_open")?,
                close: load_sym(dl, "libusb_close")?,
                claim_interface: load_sym(dl, "libusb_claim_interface")?,
                release_interface: load_sym(dl, "libusb_release_interface")?,
                set_configuration: load_sym(dl, "libusb_set_configuration")?,
                set_interface_alt_setting: load_sym(dl, "libusb_set_interface_alt_setting")?,
                reset_device: load_sym(dl, "libusb_reset_device")?,
                get_string_descriptor_ascii: load_sym(dl, "libusb_get_string_descriptor_ascii")?,
                control_transfer: load_sym(dl, "libusb_control_transfer")?,
                bulk_transfer: load_sym(dl, "libusb_bulk_transfer")?,
            })
        }
    }
}

/// Raw USB RecoveryTransport backed by dynamically loaded libusb-1.0.0.dylib.
/// On iOS 17+, ensure the binary has USB Host entitlements (e.g. via iUSBHost `iusb-grant`).
pub struct LibusbRecoveryTransport {
    api: LibusbApi,
    ctx: *mut c_void,
    handle: *mut c_void,
    product_id: u16,
    serial: String,
    claimed_iface: Option<c_int>,
}

unsafe impl Send for LibusbRecoveryTransport {}
unsafe impl Sync for LibusbRecoveryTransport {}

impl std::fmt::Debug for LibusbRecoveryTransport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LibusbRecoveryTransport")
            .field("product_id", &format_args!("0x{:04x}", self.product_id))
            .field("serial", &self.serial)
            .finish()
    }
}

impl Drop for LibusbRecoveryTransport {
    fn drop(&mut self) {
        unsafe {
            if let Some(iface) = self.claimed_iface {
                (self.api.release_interface)(self.handle, iface);
            }
            if !self.handle.is_null() {
                (self.api.close)(self.handle);
            }
            if !self.ctx.is_null() {
                (self.api.exit)(self.ctx);
            }
        }
    }
}

impl LibusbRecoveryTransport {
    pub fn open_first() -> IdtResult<Self> {
        let api = LibusbApi::load()?;
        let mut ctx: *mut c_void = std::ptr::null_mut();
        let rc = unsafe { (api.init)(&mut ctx) };
        if rc != 0 || ctx.is_null() {
            return Err(IdtError::Internal(format!("libusb_init failed: {rc}")));
        }

        let mut list: *mut *mut c_void = std::ptr::null_mut();
        let count = unsafe { (api.get_device_list)(ctx, &mut list) };
        if count < 0 {
            unsafe { (api.exit)(ctx) };
            return Err(IdtError::Internal(format!("libusb_get_device_list failed: {count}")));
        }

        let mut found: Option<(*mut c_void, u16, u8)> = None;
        for i in 0..(count as usize) {
            let dev = unsafe { *list.add(i) };
            let mut desc = std::mem::MaybeUninit::<LibusbDeviceDescriptor>::zeroed();
            if unsafe { (api.get_device_descriptor)(dev, desc.as_mut_ptr()) } == 0 {
                let d = unsafe { desc.assume_init() };
                if d.id_vendor == APPLE_VID && RECOVERY_PIDS.contains(&d.id_product) {
                    let mut handle: *mut c_void = std::ptr::null_mut();
                    let orc = unsafe { (api.open)(dev, &mut handle) };
                    if orc == 0 && !handle.is_null() {
                        found = Some((handle, d.id_product, d.i_serial_number));
                        break;
                    }
                }
            }
        }
        unsafe { (api.free_device_list)(list, 1) };

        let Some((handle, product_id, i_serial)) = found else {
            unsafe { (api.exit)(ctx) };
            return Err(IdtError::NoDevice);
        };

        let mut serial_buf = [0u8; 512];
        let slen = if i_serial != 0 {
            unsafe {
                (api.get_string_descriptor_ascii)(
                    handle,
                    i_serial,
                    serial_buf.as_mut_ptr(),
                    serial_buf.len() as c_int,
                )
            }
        } else {
            0
        };
        let serial = if slen > 0 {
            String::from_utf8_lossy(&serial_buf[..slen as usize]).into_owned()
        } else {
            String::new()
        };

        let claimed_iface = if unsafe { (api.claim_interface)(handle, 0) } == 0 {
            Some(0)
        } else {
            None
        };

        Ok(Self {
            api,
            ctx,
            handle,
            product_id,
            serial,
            claimed_iface,
        })
    }
}

impl RecoveryTransport for LibusbRecoveryTransport {
    fn control_out<'a>(
        &'a mut self,
        setup: ControlSetup,
        data: &'a [u8],
        timeout_ms: u32,
    ) -> RecoveryFuture<'a, usize> {
        let mut buf = data.to_vec();
        let rc = unsafe {
            (self.api.control_transfer)(
                self.handle,
                setup.request_type,
                setup.request,
                setup.value,
                setup.index,
                buf.as_mut_ptr(),
                buf.len() as u16,
                timeout_ms,
            )
        };
        Box::pin(async move {
            if rc < 0 {
                Err(IdeviceError::InternalError(format!(
                    "libusb control_out failed: {rc}"
                )))
            } else {
                Ok(rc as usize)
            }
        })
    }

    fn control_in<'a>(
        &'a mut self,
        setup: ControlSetup,
        length: u16,
        timeout_ms: u32,
    ) -> RecoveryFuture<'a, Vec<u8>> {
        let mut buf = vec![0u8; length as usize];
        let rc = unsafe {
            (self.api.control_transfer)(
                self.handle,
                setup.request_type,
                setup.request,
                setup.value,
                setup.index,
                buf.as_mut_ptr(),
                length,
                timeout_ms,
            )
        };
        Box::pin(async move {
            if rc < 0 {
                Err(IdeviceError::InternalError(format!(
                    "libusb control_in failed: {rc}"
                )))
            } else {
                buf.truncate(rc as usize);
                Ok(buf)
            }
        })
    }

    fn bulk_out<'a>(
        &'a mut self,
        endpoint: u8,
        data: &'a [u8],
        timeout_ms: u32,
    ) -> RecoveryFuture<'a, usize> {
        let mut buf = data.to_vec();
        let mut transferred: c_int = 0;
        let rc = unsafe {
            (self.api.bulk_transfer)(
                self.handle,
                endpoint,
                buf.as_mut_ptr(),
                buf.len() as c_int,
                &mut transferred,
                timeout_ms,
            )
        };
        Box::pin(async move {
            if rc != 0 {
                Err(IdeviceError::InternalError(format!(
                    "libusb bulk_out failed: {rc}"
                )))
            } else {
                Ok(transferred.max(0) as usize)
            }
        })
    }

    fn serial_number(&mut self) -> RecoveryFuture<'_, String> {
        let s = self.serial.clone();
        Box::pin(async move { Ok(s) })
    }

    fn product_id(&self) -> u16 {
        self.product_id
    }

    fn set_configuration(&mut self, config: u8) -> RecoveryFuture<'_, ()> {
        let rc = unsafe { (self.api.set_configuration)(self.handle, config as c_int) };
        Box::pin(async move {
            if rc != 0 {
                Err(IdeviceError::InternalError(format!(
                    "libusb set_configuration failed: {rc}"
                )))
            } else {
                Ok(())
            }
        })
    }

    fn claim_interface(&mut self, iface: u8, alt_setting: u8) -> RecoveryFuture<'_, ()> {
        if let Some(prev) = self.claimed_iface.take() {
            unsafe { (self.api.release_interface)(self.handle, prev) };
        }
        let rc = unsafe { (self.api.claim_interface)(self.handle, iface as c_int) };
        if rc == 0 {
            self.claimed_iface = Some(iface as c_int);
            let arc = unsafe {
                (self.api.set_interface_alt_setting)(self.handle, iface as c_int, alt_setting as c_int)
            };
            Box::pin(async move {
                if arc != 0 {
                    Err(IdeviceError::InternalError(format!(
                        "libusb set_interface_alt_setting failed: {arc}"
                    )))
                } else {
                    Ok(())
                }
            })
        } else {
            Box::pin(async move {
                Err(IdeviceError::InternalError(format!(
                    "libusb claim_interface failed: {rc}"
                )))
            })
        }
    }

    fn reset(&mut self) -> RecoveryFuture<'_, ()> {
        let rc = unsafe { (self.api.reset_device)(self.handle) };
        Box::pin(async move {
            if rc != 0 {
                Err(IdeviceError::InternalError(format!(
                    "libusb reset_device failed: {rc}"
                )))
            } else {
                Ok(())
            }
        })
    }
}

/// Puts a normal-mode paired device into Recovery mode via lockdownd.
pub async fn enter_recovery(udid: Option<&str>) -> IdtResult<()> {
    run_power_action(udid, PowerAction::Recovery).await
}

/// Queries iBoot/DFU device info over a raw USB RecoveryTransport.
pub async fn recovery_info_with_transport(
    transport: Box<dyn RecoveryTransport>,
) -> IdtResult<RecoveryInfo> {
    let dev = RecoveryDevice::new(transport).await?;
    Ok(RecoveryInfo::from_device(&dev))
}

/// Queries iBoot/DFU info for the first connected Recovery/DFU Apple device via libusb.
pub async fn recovery_info() -> IdtResult<RecoveryInfo> {
    let transport = Box::new(LibusbRecoveryTransport::open_first()?);
    recovery_info_with_transport(transport).await
}

/// Sets auto-boot=true, saves env, and reboots a Recovery-mode device back to normal iOS.
pub async fn exit_recovery_with_transport(
    transport: Box<dyn RecoveryTransport>,
) -> IdtResult<()> {
    let mut dev = RecoveryDevice::new(transport).await?;
    dev.set_autoboot(true).await?;
    dev.send_command("saveenv").await?;
    dev.reboot().await?;
    Ok(())
}

/// Exits Recovery mode for the first connected Recovery Apple device via libusb.
pub async fn exit_recovery() -> IdtResult<()> {
    let transport = Box::new(LibusbRecoveryTransport::open_first()?);
    exit_recovery_with_transport(transport).await
}

/// Sends a raw iBoot command to a Recovery-mode device.
pub async fn recovery_command_with_transport(
    transport: Box<dyn RecoveryTransport>,
    command: &str,
) -> IdtResult<()> {
    let mut dev = RecoveryDevice::new(transport).await?;
    dev.send_command(command).await?;
    Ok(())
}

/// Sends a raw iBoot command to the first connected Recovery Apple device via libusb.
pub async fn recovery_command(command: &str) -> IdtResult<()> {
    let transport = Box::new(LibusbRecoveryTransport::open_first()?);
    recovery_command_with_transport(transport, command).await
}
