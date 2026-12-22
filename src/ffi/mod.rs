pub mod files_apps;
pub mod rsd_wireless;

use std::ffi::{CStr, CString};
use std::future::Future;
use std::os::raw::{c_char, c_int, c_void};
use std::sync::OnceLock;

use serde::Serialize;

use crate::devmode::DevModeAction;
use crate::error::{IdtError, IdtResult};
use crate::power::PowerAction;

static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
static VERSION_CSTR: &[u8] = concat!(env!("CARGO_PKG_VERSION"), "\0").as_bytes();

pub(super) fn rt() -> &'static tokio::runtime::Runtime {
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("failed to create tokio runtime")
    })
}

pub(super) unsafe fn cstr_opt<'a>(p: *const c_char) -> Option<&'a str> {
    if p.is_null() {
        None
    } else {
        CStr::from_ptr(p).to_str().ok().filter(|s| !s.is_empty())
    }
}

pub(super) unsafe fn write_cstr(slot: *mut *mut c_char, s: &str) {
    if !slot.is_null() {
        let clean = s.replace('\0', "");
        if let Ok(cs) = CString::new(clean) {
            *slot = cs.into_raw();
        }
    }
}

pub(super) unsafe fn clear_ptr(slot: *mut *mut c_char) {
    if !slot.is_null() {
        *slot = std::ptr::null_mut();
    }
}

pub(super) unsafe fn finish_err(err: IdtError, out_err: *mut *mut c_char) -> c_int {
    let code = err.code();
    write_cstr(out_err, &err.to_string());
    code
}

pub(super) unsafe fn run_json<T, F>(fut: F, out_json: *mut *mut c_char, out_err: *mut *mut c_char) -> c_int
where
    T: Serialize,
    F: Future<Output = IdtResult<T>>,
{
    clear_ptr(out_json);
    clear_ptr(out_err);
    match rt().block_on(fut) {
        Ok(val) => match serde_json::to_string(&val) {
            Ok(j) => {
                write_cstr(out_json, &j);
                0
            }
            Err(e) => finish_err(IdtError::Json(e), out_err),
        },
        Err(e) => finish_err(e, out_err),
    }
}

pub(super) unsafe fn run_unit<T, F>(fut: F, out_err: *mut *mut c_char) -> c_int
where
    F: Future<Output = IdtResult<T>>,
{
    clear_ptr(out_err);
    match rt().block_on(fut) {
        Ok(_) => 0,
        Err(e) => finish_err(e, out_err),
    }
}

#[no_mangle]
pub extern "C" fn idt_version() -> *const c_char {
    VERSION_CSTR.as_ptr() as *const c_char
}

#[no_mangle]
pub unsafe extern "C" fn idt_string_free(s: *mut c_char) {
    if !s.is_null() {
        drop(CString::from_raw(s));
    }
}

#[no_mangle]
pub unsafe extern "C" fn idt_list_devices_json(
    out_json: *mut *mut c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    run_json(crate::conn::list_devices(), out_json, out_err)
}

#[no_mangle]
pub unsafe extern "C" fn idt_pair(udid: *const c_char, out_err: *mut *mut c_char) -> c_int {
    run_unit(crate::conn::pair_device(cstr_opt(udid)), out_err)
}

#[no_mangle]
pub unsafe extern "C" fn idt_unpair(udid: *const c_char, out_err: *mut *mut c_char) -> c_int {
    run_unit(crate::conn::unpair_device(cstr_opt(udid)), out_err)
}

#[no_mangle]
pub unsafe extern "C" fn idt_inspect_json(
    udid: *const c_char,
    out_json: *mut *mut c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    run_json(
        crate::inspect::inspect_device(cstr_opt(udid)),
        out_json,
        out_err,
    )
}

#[no_mangle]
pub unsafe extern "C" fn idt_battery_json(
    udid: *const c_char,
    out_json: *mut *mut c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    run_json(
        crate::inspect::battery_report(cstr_opt(udid)),
        out_json,
        out_err,
    )
}

#[no_mangle]
pub unsafe extern "C" fn idt_lockdown_get_json(
    udid: *const c_char,
    domain: *const c_char,
    key: *const c_char,
    out_json: *mut *mut c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    run_json(
        crate::inspect::lockdown_get(cstr_opt(udid), cstr_opt(domain), cstr_opt(key)),
        out_json,
        out_err,
    )
}

#[no_mangle]
pub unsafe extern "C" fn idt_set_device_name(
    udid: *const c_char,
    new_name: *const c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    clear_ptr(out_err);
    let Some(name) = cstr_opt(new_name) else {
        return finish_err(IdtError::InvalidArg("missing device name".into()), out_err);
    };
    run_unit(crate::inspect::set_device_name(cstr_opt(udid), name), out_err)
}

#[no_mangle]
pub unsafe extern "C" fn idt_diag_mobilegestalt_json(
    udid: *const c_char,
    keys_csv: *const c_char,
    out_json: *mut *mut c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    clear_ptr(out_json);
    clear_ptr(out_err);
    let Some(csv) = cstr_opt(keys_csv) else {
        return finish_err(IdtError::InvalidArg("missing keys_csv".into()), out_err);
    };
    let keys: Vec<String> = csv
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect();
    run_json(
        crate::inspect::diag_mobilegestalt(cstr_opt(udid), keys),
        out_json,
        out_err,
    )
}

#[no_mangle]
pub unsafe extern "C" fn idt_diag_ioregistry_json(
    udid: *const c_char,
    plane: *const c_char,
    name: *const c_char,
    entry_class: *const c_char,
    out_json: *mut *mut c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    run_json(
        crate::inspect::diag_ioregistry(
            cstr_opt(udid),
            cstr_opt(plane),
            cstr_opt(name),
            cstr_opt(entry_class),
        ),
        out_json,
        out_err,
    )
}

#[no_mangle]
pub unsafe extern "C" fn idt_power_action(
    udid: *const c_char,
    action: c_int,
    out_err: *mut *mut c_char,
) -> c_int {
    clear_ptr(out_err);
    let act = match action {
        0 => PowerAction::Restart,
        1 => PowerAction::Shutdown,
        2 => PowerAction::Sleep,
        3 => PowerAction::Recovery,
        _ => {
            return finish_err(
                IdtError::InvalidArg(format!("unknown power action {action}")),
                out_err,
            )
        }
    };
    run_unit(crate::power::run_power_action(cstr_opt(udid), act), out_err)
}

#[no_mangle]
pub unsafe extern "C" fn idt_devmode_status_json(
    udid: *const c_char,
    out_json: *mut *mut c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    run_json(crate::devmode::devmode_status(cstr_opt(udid)), out_json, out_err)
}

#[no_mangle]
pub unsafe extern "C" fn idt_devmode_action(
    udid: *const c_char,
    action: c_int,
    out_err: *mut *mut c_char,
) -> c_int {
    clear_ptr(out_err);
    let act = match action {
        0 => DevModeAction::Reveal,
        1 => DevModeAction::Enable,
        2 => DevModeAction::Accept,
        _ => {
            return finish_err(
                IdtError::InvalidArg(format!("unknown devmode action {action}")),
                out_err,
            )
        }
    };
    run_unit(crate::devmode::run_devmode_action(cstr_opt(udid), act), out_err)
}

#[no_mangle]
pub unsafe extern "C" fn idt_recovery_info_json(
    out_json: *mut *mut c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    run_json(crate::recovery::recovery_info(), out_json, out_err)
}

#[no_mangle]
pub unsafe extern "C" fn idt_recovery_exit(out_err: *mut *mut c_char) -> c_int {
    run_unit(crate::recovery::exit_recovery(), out_err)
}

#[no_mangle]
pub unsafe extern "C" fn idt_recovery_cmd(
    command: *const c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    clear_ptr(out_err);
    let Some(cmd) = cstr_opt(command) else {
        return finish_err(IdtError::InvalidArg("command required".into()), out_err);
    };
    run_unit(crate::recovery::recovery_command(cmd), out_err)
}


/// Callback invoked for each Annex-B HEVC chunk. Return non-zero to continue, 0 to stop.
pub type IdtDisplayFrameCb =
    Option<unsafe extern "C" fn(data: *const u8, len: usize, user_data: *mut c_void) -> c_int>;

pub type AptSyslogCb = extern "C" fn(*const c_char, *mut c_void) -> bool;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_is_non_empty_cstr() {
        let s = unsafe { CStr::from_ptr(idt_version()) }
            .to_str()
            .expect("valid utf8");
        assert_eq!(s, env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn null_args_return_invalid_arg_cleanly() {
        let mut err: *mut c_char = std::ptr::null_mut();
        let rc = unsafe { idt_set_device_name(std::ptr::null(), std::ptr::null(), &mut err) };
        assert_eq!(rc, -1);
        assert!(!err.is_null());
        unsafe { idt_string_free(err) };
    }
}
