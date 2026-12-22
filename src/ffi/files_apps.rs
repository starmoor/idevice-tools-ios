use std::ffi::CString;
use std::os::raw::{c_char, c_int, c_void};

use crate::error::IdtError;
use crate::fs::FsScope;
use crate::springboard::WallpaperKind;

use super::{clear_ptr, cstr_opt, finish_err, run_json, run_unit, AptSyslogCb};

#[no_mangle]
pub unsafe extern "C" fn idt_fs_stat_json(
    udid: *const c_char,
    app_bundle_id: *const c_char,
    remote_path: *const c_char,
    out_json: *mut *mut c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    clear_ptr(out_json);
    clear_ptr(out_err);
    let Some(rp) = cstr_opt(remote_path) else {
        return finish_err(IdtError::InvalidArg("missing path".into()), out_err);
    };
    let scope = FsScope::from_parts(cstr_opt(app_bundle_id), false);
    run_json(crate::fs::fs_stat(cstr_opt(udid), &scope, rp), out_json, out_err)
}

#[no_mangle]
pub unsafe extern "C" fn idt_fs_ls_json(
    udid: *const c_char,
    app_bundle_id: *const c_char,
    remote_path: *const c_char,
    out_json: *mut *mut c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    let rpath = cstr_opt(remote_path).unwrap_or("/");
    let scope = FsScope::from_parts(cstr_opt(app_bundle_id), false);
    run_json(crate::fs::fs_ls(cstr_opt(udid), &scope, rpath), out_json, out_err)
}

#[no_mangle]
pub unsafe extern "C" fn idt_fs_pull(
    udid: *const c_char,
    app_bundle_id: *const c_char,
    remote_path: *const c_char,
    local_path: *const c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    clear_ptr(out_err);
    let (Some(rp), Some(lp)) = (cstr_opt(remote_path), cstr_opt(local_path)) else {
        return finish_err(IdtError::InvalidArg("missing path".into()), out_err);
    };
    let scope = FsScope::from_parts(cstr_opt(app_bundle_id), false);
    run_unit(crate::fs::fs_pull(cstr_opt(udid), &scope, rp, lp), out_err)
}

#[no_mangle]
pub unsafe extern "C" fn idt_fs_push(
    udid: *const c_char,
    app_bundle_id: *const c_char,
    local_path: *const c_char,
    remote_path: *const c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    clear_ptr(out_err);
    let (Some(lp), Some(rp)) = (cstr_opt(local_path), cstr_opt(remote_path)) else {
        return finish_err(IdtError::InvalidArg("missing path".into()), out_err);
    };
    let scope = FsScope::from_parts(cstr_opt(app_bundle_id), false);
    run_unit(crate::fs::fs_push(cstr_opt(udid), &scope, lp, rp), out_err)
}

#[no_mangle]
pub unsafe extern "C" fn idt_fs_mkdir(
    udid: *const c_char,
    app_bundle_id: *const c_char,
    remote_path: *const c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    clear_ptr(out_err);
    let Some(rp) = cstr_opt(remote_path) else {
        return finish_err(IdtError::InvalidArg("missing path".into()), out_err);
    };
    let scope = FsScope::from_parts(cstr_opt(app_bundle_id), false);
    run_unit(crate::fs::fs_mkdir(cstr_opt(udid), &scope, rp), out_err)
}

#[no_mangle]
pub unsafe extern "C" fn idt_fs_rename(
    udid: *const c_char,
    app_bundle_id: *const c_char,
    src_path: *const c_char,
    dst_path: *const c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    clear_ptr(out_err);
    let (Some(src), Some(dst)) = (cstr_opt(src_path), cstr_opt(dst_path)) else {
        return finish_err(IdtError::InvalidArg("missing path".into()), out_err);
    };
    let scope = FsScope::from_parts(cstr_opt(app_bundle_id), false);
    run_unit(crate::fs::fs_rename(cstr_opt(udid), &scope, src, dst), out_err)
}

#[no_mangle]
pub unsafe extern "C" fn idt_fs_rm(
    udid: *const c_char,
    app_bundle_id: *const c_char,
    remote_path: *const c_char,
    recursive: bool,
    out_err: *mut *mut c_char,
) -> c_int {
    clear_ptr(out_err);
    let Some(rp) = cstr_opt(remote_path) else {
        return finish_err(IdtError::InvalidArg("missing path".into()), out_err);
    };
    let scope = FsScope::from_parts(cstr_opt(app_bundle_id), false);
    run_unit(crate::fs::fs_rm(cstr_opt(udid), &scope, rp, recursive), out_err)
}

#[no_mangle]
pub unsafe extern "C" fn idt_app_list_json(
    udid: *const c_char,
    app_type: *const c_char,
    out_json: *mut *mut c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    run_json(
        crate::app::app_list(cstr_opt(udid), cstr_opt(app_type)),
        out_json,
        out_err,
    )
}

#[no_mangle]
pub unsafe extern "C" fn idt_app_install(
    udid: *const c_char,
    local_ipa_path: *const c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    clear_ptr(out_err);
    let Some(p) = cstr_opt(local_ipa_path) else {
        return finish_err(IdtError::InvalidArg("missing IPA path".into()), out_err);
    };
    run_unit(crate::app::app_install(cstr_opt(udid), p), out_err)
}

#[no_mangle]
pub unsafe extern "C" fn idt_app_uninstall(
    udid: *const c_char,
    bundle_id: *const c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    clear_ptr(out_err);
    let Some(b) = cstr_opt(bundle_id) else {
        return finish_err(IdtError::InvalidArg("missing bundle_id".into()), out_err);
    };
    run_unit(crate::app::app_uninstall(cstr_opt(udid), b), out_err)
}

#[no_mangle]
pub unsafe extern "C" fn idt_profiles_json(
    udid: *const c_char,
    out_json: *mut *mut c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    run_json(crate::app::list_profiles(cstr_opt(udid)), out_json, out_err)
}

#[no_mangle]
pub unsafe extern "C" fn idt_profile_install(
    udid: *const c_char,
    local_profile_path: *const c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    clear_ptr(out_err);
    let Some(p) = cstr_opt(local_profile_path) else {
        return finish_err(IdtError::InvalidArg("missing profile path".into()), out_err);
    };
    run_unit(crate::app::install_profile(cstr_opt(udid), p), out_err)
}

#[no_mangle]
pub unsafe extern "C" fn idt_profile_remove(
    udid: *const c_char,
    profile_uuid: *const c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    clear_ptr(out_err);
    let Some(id) = cstr_opt(profile_uuid) else {
        return finish_err(IdtError::InvalidArg("missing profile_uuid".into()), out_err);
    };
    run_unit(crate::app::remove_profile(cstr_opt(udid), id), out_err)
}

#[no_mangle]
pub unsafe extern "C" fn idt_crash_flush(udid: *const c_char, out_err: *mut *mut c_char) -> c_int {
    run_unit(crate::crash::crash_flush(cstr_opt(udid)), out_err)
}

#[no_mangle]
pub unsafe extern "C" fn idt_crash_ls_json(
    udid: *const c_char,
    dir_path: *const c_char,
    out_json: *mut *mut c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    run_json(
        crate::crash::crash_ls(cstr_opt(udid), cstr_opt(dir_path)),
        out_json,
        out_err,
    )
}

#[no_mangle]
pub unsafe extern "C" fn idt_crash_pull(
    udid: *const c_char,
    remote_path: *const c_char,
    local_path: *const c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    clear_ptr(out_err);
    let (Some(rp), Some(lp)) = (cstr_opt(remote_path), cstr_opt(local_path)) else {
        return finish_err(IdtError::InvalidArg("missing path".into()), out_err);
    };
    run_unit(crate::crash::crash_pull(cstr_opt(udid), rp, lp), out_err)
}

#[no_mangle]
pub unsafe extern "C" fn idt_crash_rm(
    udid: *const c_char,
    remote_path: *const c_char,
    recursive: bool,
    out_err: *mut *mut c_char,
) -> c_int {
    clear_ptr(out_err);
    let Some(rp) = cstr_opt(remote_path) else {
        return finish_err(IdtError::InvalidArg("missing path".into()), out_err);
    };
    run_unit(crate::crash::crash_rm(cstr_opt(udid), rp, recursive), out_err)
}

#[no_mangle]
pub unsafe extern "C" fn idt_sb_icon_png(
    udid: *const c_char,
    bundle_id: *const c_char,
    local_png_path: *const c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    clear_ptr(out_err);
    let (Some(b), Some(lp)) = (cstr_opt(bundle_id), cstr_opt(local_png_path)) else {
        return finish_err(IdtError::InvalidArg("missing bundle_id or path".into()), out_err);
    };
    run_unit(
        crate::springboard::save_app_icon_png(cstr_opt(udid), b, lp),
        out_err,
    )
}

#[no_mangle]
pub unsafe extern "C" fn idt_sb_wallpaper_png(
    udid: *const c_char,
    kind: c_int,
    local_png_path: *const c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    clear_ptr(out_err);
    let Some(lp) = cstr_opt(local_png_path) else {
        return finish_err(IdtError::InvalidArg("missing path".into()), out_err);
    };
    let wk = match kind {
        0 => WallpaperKind::HomeScreen,
        1 => WallpaperKind::LockScreen,
        _ => {
            return finish_err(
                IdtError::InvalidArg(format!("unknown wallpaper kind {kind}")),
                out_err,
            )
        }
    };
    run_unit(
        crate::springboard::save_wallpaper_png(cstr_opt(udid), wk, lp),
        out_err,
    )
}

#[no_mangle]
pub unsafe extern "C" fn idt_sb_orientation_json(
    udid: *const c_char,
    out_json: *mut *mut c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    run_json(
        crate::springboard::get_orientation(cstr_opt(udid)),
        out_json,
        out_err,
    )
}

#[no_mangle]
pub unsafe extern "C" fn idt_sb_icon_state_json(
    udid: *const c_char,
    out_json: *mut *mut c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    run_json(
        crate::springboard::get_icon_state(cstr_opt(udid)),
        out_json,
        out_err,
    )
}

#[no_mangle]
pub unsafe extern "C" fn idt_trace_pids_json(
    udid: *const c_char,
    out_json: *mut *mut c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    run_json(crate::trace::trace_pids(cstr_opt(udid)), out_json, out_err)
}

#[no_mangle]
pub unsafe extern "C" fn idt_trace_stream_json(
    udid: *const c_char,
    pid: i64,
    filter: *const c_char,
    max_lines: usize,
    cb: Option<AptSyslogCb>,
    userdata: *mut c_void,
    out_err: *mut *mut c_char,
) -> c_int {
    clear_ptr(out_err);
    let Some(cb) = cb else {
        return finish_err(IdtError::InvalidArg("null callback".into()), out_err);
    };
    let pid_opt = if pid >= 0 { Some(pid as u32) } else { None };
    let ud = userdata as usize;
    run_unit(
        crate::trace::stream_trace(cstr_opt(udid), pid_opt, cstr_opt(filter), max_lines, |entry| {
            if let Ok(json) = serde_json::to_string(entry) {
                let clean = json.replace('\0', "");
                if let Ok(cs) = CString::new(clean) {
                    return cb(cs.as_ptr(), ud as *mut c_void);
                }
            }
            true
        }),
        out_err,
    )
}

#[no_mangle]
pub unsafe extern "C" fn idt_notify_post(
    udid: *const c_char,
    name: *const c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    clear_ptr(out_err);
    let Some(n) = cstr_opt(name) else {
        return finish_err(IdtError::InvalidArg("name required".into()), out_err);
    };
    run_unit(crate::notify::notify_post(cstr_opt(udid), n), out_err)
}

#[no_mangle]
pub unsafe extern "C" fn idt_notify_observe(
    udid: *const c_char,
    names_csv: *const c_char,
    max_events: usize,
    cb: Option<AptSyslogCb>,
    userdata: *mut c_void,
    out_err: *mut *mut c_char,
) -> c_int {
    clear_ptr(out_err);
    let Some(cb) = cb else {
        return finish_err(IdtError::InvalidArg("null callback".into()), out_err);
    };
    let names: Vec<String> = cstr_opt(names_csv)
        .map(|s| {
            s.split(',')
                .map(|x| x.trim().to_string())
                .filter(|x| !x.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let ud = userdata as usize;
    run_unit(
        crate::notify::notify_observe(cstr_opt(udid), &names, max_events, |ev| {
            let clean = ev.replace('\0', "");
            if let Ok(cs) = CString::new(clean) {
                cb(cs.as_ptr(), ud as *mut c_void)
            } else {
                true
            }
        }),
        out_err,
    )
}


#[no_mangle]
pub unsafe extern "C" fn idt_syslog_stream(
    udid: *const c_char,
    filter: *const c_char,
    max_lines: usize,
    cb: Option<AptSyslogCb>,
    userdata: *mut c_void,
    out_err: *mut *mut c_char,
) -> c_int {
    clear_ptr(out_err);
    let Some(cb) = cb else {
        return finish_err(IdtError::InvalidArg("null callback".into()), out_err);
    };
    let ud = userdata as usize;
    run_unit(
        crate::syslog::stream_syslog(cstr_opt(udid), cstr_opt(filter), max_lines, |line| {
            let clean = line.replace('\0', "");
            if let Ok(cs) = CString::new(clean) {
                cb(cs.as_ptr(), ud as *mut c_void)
            } else {
                true
            }
        }),
        out_err,
    )
}

