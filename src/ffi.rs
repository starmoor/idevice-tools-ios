use std::ffi::{CStr, CString};
use std::future::Future;
use std::os::raw::{c_char, c_int, c_void};
use std::sync::OnceLock;

use serde::Serialize;

use crate::devmode::DevModeAction;
use crate::error::{IdtError, IdtResult};
use crate::fs::FsScope;
use crate::power::PowerAction;
use crate::springboard::WallpaperKind;

static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
static VERSION_CSTR: &[u8] = concat!(env!("CARGO_PKG_VERSION"), "\0").as_bytes();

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

unsafe fn finish_err(err: IdtError, out_err: *mut *mut c_char) -> c_int {
    let code = err.code();
    write_cstr(out_err, &err.to_string());
    code
}

unsafe fn run_json<T, F>(fut: F, out_json: *mut *mut c_char, out_err: *mut *mut c_char) -> c_int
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

unsafe fn run_unit<T, F>(fut: F, out_err: *mut *mut c_char) -> c_int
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
pub unsafe extern "C" fn idt_ddi_list_json(
    udid: *const c_char,
    out_json: *mut *mut c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    run_json(crate::tunnel::ddi_list(cstr_opt(udid)), out_json, out_err)
}

#[no_mangle]
pub unsafe extern "C" fn idt_ddi_mount_developer(
    udid: *const c_char,
    dmg_path: *const c_char,
    sig_path: *const c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    clear_ptr(out_err);
    let (Some(dmg), Some(sig)) = (cstr_opt(dmg_path), cstr_opt(sig_path)) else {
        return finish_err(IdtError::InvalidArg("dmg_path and sig_path required".into()), out_err);
    };
    run_unit(crate::tunnel::ddi_mount_developer(cstr_opt(udid), dmg, sig), out_err)
}

#[no_mangle]
pub unsafe extern "C" fn idt_ddi_mount_personalized(
    udid: *const c_char,
    dmg_path: *const c_char,
    trustcache_path: *const c_char,
    manifest_path: *const c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    clear_ptr(out_err);
    let (Some(dmg), Some(tc), Some(mf)) = (
        cstr_opt(dmg_path),
        cstr_opt(trustcache_path),
        cstr_opt(manifest_path),
    ) else {
        return finish_err(
            IdtError::InvalidArg("dmg_path, trustcache_path, and manifest_path required".into()),
            out_err,
        );
    };
    run_unit(
        crate::tunnel::ddi_mount_personalized(cstr_opt(udid), dmg, tc, mf),
        out_err,
    )
}

#[no_mangle]
pub unsafe extern "C" fn idt_ddi_unmount(
    udid: *const c_char,
    mount_path: *const c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    let path = cstr_opt(mount_path).unwrap_or("/Developer");
    run_unit(crate::tunnel::ddi_unmount(cstr_opt(udid), path), out_err)
}

#[no_mangle]
pub unsafe extern "C" fn idt_jit_enable_app_json(
    udid: *const c_char,
    bundle_id: *const c_char,
    out_json: *mut *mut c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    clear_ptr(out_json);
    clear_ptr(out_err);
    let Some(bid) = cstr_opt(bundle_id) else {
        return finish_err(IdtError::InvalidArg("bundle_id required".into()), out_err);
    };
    run_json(crate::jit::jit_enable_app(cstr_opt(udid), bid), out_json, out_err)
}

#[no_mangle]
pub unsafe extern "C" fn idt_jit_enable_pid_json(
    udid: *const c_char,
    pid: u64,
    out_json: *mut *mut c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    run_json(crate::jit::jit_enable_pid(cstr_opt(udid), pid), out_json, out_err)
}

#[no_mangle]
pub unsafe extern "C" fn idt_location_set_json(
    udid: *const c_char,
    latitude: f64,
    longitude: f64,
    hold_secs: u64,
    out_json: *mut *mut c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    let hold = if hold_secs > 0 { Some(hold_secs) } else { None };
    run_json(
        crate::location::location_set(cstr_opt(udid), latitude, longitude, hold),
        out_json,
        out_err,
    )
}

#[no_mangle]
pub unsafe extern "C" fn idt_location_clear_json(
    udid: *const c_char,
    out_json: *mut *mut c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    run_json(crate::location::location_clear(cstr_opt(udid)), out_json, out_err)
}

#[no_mangle]
pub unsafe extern "C" fn idt_pasteboard_get_json(
    udid: *const c_char,
    out_json: *mut *mut c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    run_json(crate::remote::pasteboard_get_text(cstr_opt(udid)), out_json, out_err)
}

#[no_mangle]
pub unsafe extern "C" fn idt_pasteboard_set_text(
    udid: *const c_char,
    text: *const c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    clear_ptr(out_err);
    let Some(t) = cstr_opt(text) else {
        return finish_err(IdtError::InvalidArg("text required".into()), out_err);
    };
    run_unit(crate::remote::pasteboard_set_text(cstr_opt(udid), t), out_err)
}

#[no_mangle]
pub unsafe extern "C" fn idt_display_support_json(
    udid: *const c_char,
    out_json: *mut *mut c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    run_json(crate::remote::display_support_info(cstr_opt(udid)), out_json, out_err)
}

#[no_mangle]
pub unsafe extern "C" fn idt_display_status_json(
    udid: *const c_char,
    out_json: *mut *mut c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    run_json(crate::remote::display_status(cstr_opt(udid)), out_json, out_err)
}

#[no_mangle]
pub unsafe extern "C" fn idt_display_stop(
    udid: *const c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    run_unit(crate::remote::display_stop(cstr_opt(udid)), out_err)
}

/// Callback invoked for each Annex-B HEVC chunk. Return non-zero to continue, 0 to stop.
pub type IdtDisplayFrameCb =
    Option<unsafe extern "C" fn(data: *const u8, len: usize, user_data: *mut c_void) -> c_int>;

#[no_mangle]
pub unsafe extern "C" fn idt_display_stream_hevc(
    udid: *const c_char,
    display_id: i64,
    max_seconds: u32,
    cb: IdtDisplayFrameCb,
    user_data: *mut c_void,
    out_stats_json: *mut *mut c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    let max_dur = if max_seconds == 0 {
        None
    } else {
        Some(std::time::Duration::from_secs(max_seconds as u64))
    };
    let ud = user_data as usize;
    run_json(
        crate::remote::display_stream_hevc(cstr_opt(udid), display_id, max_dur, move |chunk| {
            if let Some(f) = cb {
                unsafe { f(chunk.as_ptr(), chunk.len(), ud as *mut c_void) != 0 }
            } else {
                true
            }
        }),
        out_stats_json,
        out_err,
    )
}

#[no_mangle]
pub unsafe extern "C" fn idt_hid_tap(
    udid: *const c_char,
    x: u16,
    y: u16,
    out_err: *mut *mut c_char,
) -> c_int {
    run_unit(crate::remote::hid_tap(cstr_opt(udid), x, y), out_err)
}

#[no_mangle]
pub unsafe extern "C" fn idt_hid_drag(
    udid: *const c_char,
    x1: u16,
    y1: u16,
    x2: u16,
    y2: u16,
    steps: u32,
    duration_ms: u64,
    out_err: *mut *mut c_char,
) -> c_int {
    run_unit(
        crate::remote::hid_drag(cstr_opt(udid), x1, y1, x2, y2, steps, duration_ms),
        out_err,
    )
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

#[no_mangle]
pub unsafe extern "C" fn idt_ps_list_json(
    udid: *const c_char,
    out_json: *mut *mut c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    run_json(crate::process::ps_list(cstr_opt(udid)), out_json, out_err)
}

#[no_mangle]
pub unsafe extern "C" fn idt_ps_launch_json(
    udid: *const c_char,
    bundle_id: *const c_char,
    kill_existing: bool,
    out_json: *mut *mut c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    clear_ptr(out_json);
    clear_ptr(out_err);
    let Some(bid) = cstr_opt(bundle_id) else {
        return finish_err(IdtError::InvalidArg("bundle_id required".into()), out_err);
    };
    run_json(
        crate::process::ps_launch(cstr_opt(udid), bid, kill_existing),
        out_json,
        out_err,
    )
}

#[no_mangle]
pub unsafe extern "C" fn idt_ps_kill(
    udid: *const c_char,
    pid: u64,
    out_err: *mut *mut c_char,
) -> c_int {
    run_unit(crate::process::ps_kill(cstr_opt(udid), pid), out_err)
}

#[no_mangle]
pub unsafe extern "C" fn idt_sysmon_sample_json(
    udid: *const c_char,
    interval_ms: u32,
    count: usize,
    out_json: *mut *mut c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    run_json(
        crate::process::sysmon_sample(cstr_opt(udid), interval_ms, count),
        out_json,
        out_err,
    )
}

#[no_mangle]
pub unsafe extern "C" fn idt_screenshot_save(
    udid: *const c_char,
    local_path: *const c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    clear_ptr(out_err);
    let Some(path) = cstr_opt(local_path) else {
        return finish_err(IdtError::InvalidArg("local_path required".into()), out_err);
    };
    run_unit(crate::screenshot::save_screenshot(cstr_opt(udid), path), out_err)
}

#[no_mangle]
pub unsafe extern "C" fn idt_wifi_debug_set(
    udid: *const c_char,
    enabled: bool,
    out_err: *mut *mut c_char,
) -> c_int {
    run_unit(crate::conn::set_wifi_debugging(cstr_opt(udid), enabled), out_err)
}

#[no_mangle]
pub unsafe extern "C" fn idt_pair_export(
    udid: *const c_char,
    local_path: *const c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    clear_ptr(out_err);
    let Some(path) = cstr_opt(local_path) else {
        return finish_err(IdtError::InvalidArg("local_path required".into()), out_err);
    };
    run_unit(crate::conn::export_pairing_file(cstr_opt(udid), path), out_err)
}

#[no_mangle]
pub unsafe extern "C" fn idt_discover_lan_json(
    timeout_ms: u32,
    out_json: *mut *mut c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    let ms = if timeout_ms == 0 { 1500 } else { timeout_ms as u64 };
    run_json(
        crate::discover::discover_lan_devices(None, ms),
        out_json,
        out_err,
    )
}

#[no_mangle]
pub unsafe extern "C" fn idt_wireless_setup_json(
    udid: *const c_char,
    alias: *const c_char,
    host: *const c_char,
    out_json: *mut *mut c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    run_json(
        crate::store::setup_wireless_device(cstr_opt(udid), cstr_opt(alias), cstr_opt(host)),
        out_json,
        out_err,
    )
}

#[no_mangle]
pub unsafe extern "C" fn idt_wireless_list_json(
    out_json: *mut *mut c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    run_json(async { crate::store::list_wireless_devices() }, out_json, out_err)
}

#[no_mangle]
pub unsafe extern "C" fn idt_wireless_set_host(
    id_or_alias: *const c_char,
    host: *const c_char,
    port: u16,
    out_err: *mut *mut c_char,
) -> c_int {
    clear_ptr(out_err);
    let (Some(id), Some(h)) = (cstr_opt(id_or_alias), cstr_opt(host)) else {
        return finish_err(
            IdtError::InvalidArg("id_or_alias and host required".into()),
            out_err,
        );
    };
    let port_opt = if port == 0 { None } else { Some(port) };
    run_unit(async move { crate::store::set_wireless_host(id, h, port_opt) }, out_err)
}

#[no_mangle]
pub unsafe extern "C" fn idt_wireless_forget(
    id_or_alias: *const c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    clear_ptr(out_err);
    let Some(id) = cstr_opt(id_or_alias) else {
        return finish_err(IdtError::InvalidArg("id_or_alias required".into()), out_err);
    };
    run_unit(async move { crate::store::forget_wireless_device(id) }, out_err)
}

#[no_mangle]
pub unsafe extern "C" fn idt_remote_pair_usb(
    udid: *const c_char,
    pairing_file_path: *const c_char,
    hostname: *const c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    clear_ptr(out_err);
    let Some(path) = cstr_opt(pairing_file_path) else {
        return finish_err(
            IdtError::InvalidArg("pairing_file_path required".into()),
            out_err,
        );
    };
    let host = cstr_opt(hostname).unwrap_or(crate::tunnel::DEFAULT_REMOTE_HOSTNAME);
    run_unit(
        crate::tunnel::remote_pair_usb(cstr_opt(udid), path, host),
        out_err,
    )
}

#[no_mangle]
pub unsafe extern "C" fn idt_display_stream_hevc_remote(
    host: *const c_char,
    port: u16,
    pairing_file: *const c_char,
    display_id: i64,
    max_seconds: u32,
    cb: IdtDisplayFrameCb,
    user_data: *mut c_void,
    out_stats_json: *mut *mut c_char,
    out_err: *mut *mut c_char,
) -> c_int {
    clear_ptr(out_stats_json);
    clear_ptr(out_err);
    let (Some(h), Some(pf)) = (cstr_opt(host), cstr_opt(pairing_file)) else {
        return finish_err(
            IdtError::InvalidArg("host and pairing_file required".into()),
            out_err,
        );
    };
    let port = if port == 0 {
        crate::tunnel::DEFAULT_REMOTE_PAIRING_PORT
    } else {
        port
    };
    let max_dur = if max_seconds == 0 {
        None
    } else {
        Some(std::time::Duration::from_secs(max_seconds as u64))
    };
    let ud = user_data as usize;
    run_json(
        crate::remote::display_stream_hevc_remote(h, port, pf, display_id, max_dur, move |chunk| {
            if let Some(f) = cb {
                unsafe { f(chunk.as_ptr(), chunk.len(), ud as *mut c_void) != 0 }
            } else {
                true
            }
        }),
        out_stats_json,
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

pub type AptSyslogCb = extern "C" fn(*const c_char, *mut c_void) -> bool;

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
