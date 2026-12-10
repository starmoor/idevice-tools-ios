use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int, c_void};
use std::sync::OnceLock;

use crate::error::AptError;
use crate::power::PowerAction;

static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
static VERSION_CSTR: &[u8] = b"0.1.0\0";

fn rt() -> &'static tokio::runtime::Runtime {
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("failed to create tokio runtime")
    })
}

unsafe fn cstr_opt<'a>(p: *const c_char) -> Option<&'a str> {
    if p.is_null() {
        None
    } else {
        CStr::from_ptr(p).to_str().ok().filter(|s| !s.is_empty())
    }
}

unsafe fn write_cstr(slot: *mut *mut c_char, s: &str) {
    if !slot.is_null() {
        let clean = s.replace('\0', "");
        if let Ok(cs) = CString::new(clean) {
            *slot = cs.into_raw();
        }
    }
}

unsafe fn clear_ptr(slot: *mut *mut c_char) {
    if !slot.is_null() {
        *slot = std::ptr::null_mut();
    }
}

unsafe fn finish_err(err: AptError, out_err: *mut *mut c_char) -> c_int {
    let code = err.code();
    write_cstr(out_err, &err.to_string());
    code
}

#[no_mangle]
pub extern "C" fn apt_version() -> *const c_char {
    VERSION_CSTR.as_ptr() as *const c_char
}

#[no_mangle]
pub unsafe extern "C" fn apt_string_free(s: *mut c_char) {
    if !s.is_null() {
        drop(CString::from_raw(s));
    }
}

#[no_mangle]
pub unsafe extern "C" fn apt_list_devices_json(
    out_json: *mut *mut c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    clear_ptr(out_json);
    clear_ptr(out_err);
    match rt().block_on(crate::conn::list_devices()) {
        Ok(devs) => match serde_json::to_string(&devs) {
            Ok(j) => {
                write_cstr(out_json, &j);
                0
            }
            Err(e) => finish_err(AptError::Json(e), out_err),
        },
        Err(e) => finish_err(e, out_err),
    }
}

#[no_mangle]
pub unsafe extern "C" fn apt_pair(udid: *const c_char, out_err: *mut *mut c_char) -> c_int {
    clear_ptr(out_err);
    match rt().block_on(crate::conn::pair_device(cstr_opt(udid))) {
        Ok(_) => 0,
        Err(e) => finish_err(e, out_err),
    }
}

#[no_mangle]
pub unsafe extern "C" fn apt_unpair(udid: *const c_char, out_err: *mut *mut c_char) -> c_int {
    clear_ptr(out_err);
    match rt().block_on(crate::conn::unpair_device(cstr_opt(udid))) {
        Ok(_) => 0,
        Err(e) => finish_err(e, out_err),
    }
}

#[no_mangle]
pub unsafe extern "C" fn apt_inspect_json(
    udid: *const c_char,
    out_json: *mut *mut c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    clear_ptr(out_json);
    clear_ptr(out_err);
    match rt().block_on(crate::inspect::inspect_device(cstr_opt(udid))) {
        Ok(rep) => match serde_json::to_string(&rep) {
            Ok(j) => {
                write_cstr(out_json, &j);
                0
            }
            Err(e) => finish_err(AptError::Json(e), out_err),
        },
        Err(e) => finish_err(e, out_err),
    }
}

#[no_mangle]
pub unsafe extern "C" fn apt_battery_json(
    udid: *const c_char,
    out_json: *mut *mut c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    clear_ptr(out_json);
    clear_ptr(out_err);
    match rt().block_on(crate::inspect::battery_report(cstr_opt(udid))) {
        Ok(rep) => match serde_json::to_string(&rep) {
            Ok(j) => {
                write_cstr(out_json, &j);
                0
            }
            Err(e) => finish_err(AptError::Json(e), out_err),
        },
        Err(e) => finish_err(e, out_err),
    }
}

#[no_mangle]
pub unsafe extern "C" fn apt_fs_ls_json(
    udid: *const c_char,
    app_bundle_id: *const c_char,
    remote_path: *const c_char,
    out_json: *mut *mut c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    clear_ptr(out_json);
    clear_ptr(out_err);
    let rpath = match cstr_opt(remote_path) {
        Some(s) => s,
        None => "/",
    };
    match rt().block_on(crate::fs::fs_ls(
        cstr_opt(udid),
        cstr_opt(app_bundle_id),
        rpath,
    )) {
        Ok(list) => match serde_json::to_string(&list) {
            Ok(j) => {
                write_cstr(out_json, &j);
                0
            }
            Err(e) => finish_err(AptError::Json(e), out_err),
        },
        Err(e) => finish_err(e, out_err),
    }
}

#[no_mangle]
pub unsafe extern "C" fn apt_fs_pull(
    udid: *const c_char,
    app_bundle_id: *const c_char,
    remote_path: *const c_char,
    local_path: *const c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    clear_ptr(out_err);
    let (Some(rp), Some(lp)) = (cstr_opt(remote_path), cstr_opt(local_path)) else {
        return finish_err(AptError::InvalidArg("missing path".into()), out_err);
    };
    match rt().block_on(crate::fs::fs_pull(
        cstr_opt(udid),
        cstr_opt(app_bundle_id),
        rp,
        lp,
    )) {
        Ok(_) => 0,
        Err(e) => finish_err(e, out_err),
    }
}

#[no_mangle]
pub unsafe extern "C" fn apt_fs_push(
    udid: *const c_char,
    app_bundle_id: *const c_char,
    local_path: *const c_char,
    remote_path: *const c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    clear_ptr(out_err);
    let (Some(lp), Some(rp)) = (cstr_opt(local_path), cstr_opt(remote_path)) else {
        return finish_err(AptError::InvalidArg("missing path".into()), out_err);
    };
    match rt().block_on(crate::fs::fs_push(
        cstr_opt(udid),
        cstr_opt(app_bundle_id),
        lp,
        rp,
    )) {
        Ok(_) => 0,
        Err(e) => finish_err(e, out_err),
    }
}

#[no_mangle]
pub unsafe extern "C" fn apt_fs_mkdir(
    udid: *const c_char,
    app_bundle_id: *const c_char,
    remote_path: *const c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    clear_ptr(out_err);
    let Some(rp) = cstr_opt(remote_path) else {
        return finish_err(AptError::InvalidArg("missing path".into()), out_err);
    };
    match rt().block_on(crate::fs::fs_mkdir(
        cstr_opt(udid),
        cstr_opt(app_bundle_id),
        rp,
    )) {
        Ok(_) => 0,
        Err(e) => finish_err(e, out_err),
    }
}

#[no_mangle]
pub unsafe extern "C" fn apt_fs_rm(
    udid: *const c_char,
    app_bundle_id: *const c_char,
    remote_path: *const c_char,
    recursive: bool,
    out_err: *mut *mut c_char,
) -> c_int {
    clear_ptr(out_err);
    let Some(rp) = cstr_opt(remote_path) else {
        return finish_err(AptError::InvalidArg("missing path".into()), out_err);
    };
    match rt().block_on(crate::fs::fs_rm(
        cstr_opt(udid),
        cstr_opt(app_bundle_id),
        rp,
        recursive,
    )) {
        Ok(_) => 0,
        Err(e) => finish_err(e, out_err),
    }
}

#[no_mangle]
pub unsafe extern "C" fn apt_app_list_json(
    udid: *const c_char,
    app_type: *const c_char,
    out_json: *mut *mut c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    clear_ptr(out_json);
    clear_ptr(out_err);
    match rt().block_on(crate::app::app_list(cstr_opt(udid), cstr_opt(app_type))) {
        Ok(apps) => match serde_json::to_string(&apps) {
            Ok(j) => {
                write_cstr(out_json, &j);
                0
            }
            Err(e) => finish_err(AptError::Json(e), out_err),
        },
        Err(e) => finish_err(e, out_err),
    }
}

#[no_mangle]
pub unsafe extern "C" fn apt_app_install(
    udid: *const c_char,
    local_ipa_path: *const c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    clear_ptr(out_err);
    let Some(p) = cstr_opt(local_ipa_path) else {
        return finish_err(AptError::InvalidArg("missing IPA path".into()), out_err);
    };
    match rt().block_on(crate::app::app_install(cstr_opt(udid), p)) {
        Ok(_) => 0,
        Err(e) => finish_err(e, out_err),
    }
}

#[no_mangle]
pub unsafe extern "C" fn apt_app_uninstall(
    udid: *const c_char,
    bundle_id: *const c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    clear_ptr(out_err);
    let Some(b) = cstr_opt(bundle_id) else {
        return finish_err(AptError::InvalidArg("missing bundle_id".into()), out_err);
    };
    match rt().block_on(crate::app::app_uninstall(cstr_opt(udid), b)) {
        Ok(_) => 0,
        Err(e) => finish_err(e, out_err),
    }
}

#[no_mangle]
pub unsafe extern "C" fn apt_profiles_json(
    udid: *const c_char,
    out_json: *mut *mut c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    clear_ptr(out_json);
    clear_ptr(out_err);
    match rt().block_on(crate::app::list_profiles(cstr_opt(udid))) {
        Ok(list) => match serde_json::to_string(&list) {
            Ok(j) => {
                write_cstr(out_json, &j);
                0
            }
            Err(e) => finish_err(AptError::Json(e), out_err),
        },
        Err(e) => finish_err(e, out_err),
    }
}

#[no_mangle]
pub unsafe extern "C" fn apt_power_action(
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
                AptError::InvalidArg(format!("unknown power action {action}")),
                out_err,
            )
        }
    };
    match rt().block_on(crate::power::run_power_action(cstr_opt(udid), act)) {
        Ok(_) => 0,
        Err(e) => finish_err(e, out_err),
    }
}

pub type AptSyslogCb = extern "C" fn(*const c_char, *mut c_void) -> bool;

#[no_mangle]
pub unsafe extern "C" fn apt_syslog_stream(
    udid: *const c_char,
    filter: *const c_char,
    max_lines: usize,
    cb: Option<AptSyslogCb>,
    userdata: *mut c_void,
    out_err: *mut *mut c_char,
) -> c_int {
    clear_ptr(out_err);
    let Some(cb) = cb else {
        return finish_err(AptError::InvalidArg("null callback".into()), out_err);
    };
    let ud = userdata as usize;
    match rt().block_on(crate::syslog::stream_syslog(
        cstr_opt(udid),
        cstr_opt(filter),
        max_lines,
        |line| {
            let clean = line.replace('\0', "");
            if let Ok(cs) = CString::new(clean) {
                cb(cs.as_ptr(), ud as *mut c_void)
            } else {
                true
            }
        },
    )) {
        Ok(_) => 0,
        Err(e) => finish_err(e, out_err),
    }
}
