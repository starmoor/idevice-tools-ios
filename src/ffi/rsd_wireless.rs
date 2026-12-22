use std::os::raw::{c_char, c_int, c_void};

use crate::error::IdtError;

use super::{clear_ptr, cstr_opt, finish_err, run_json, run_unit, IdtDisplayFrameCb};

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

