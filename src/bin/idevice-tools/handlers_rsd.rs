use idevicetools::jit::{jit_enable_app_on, jit_enable_pid_on};
use idevicetools::location::{location_clear_on, location_set_on};
use idevicetools::process::{ps_kill_on, ps_launch_on, ps_list_on, sysmon_sample_on};
use idevicetools::recovery::{enter_recovery, exit_recovery, recovery_command, recovery_info};
use idevicetools::remote::{
    display_status_on, display_stop_on, display_stream_hevc, display_stream_hevc_remote,
    display_support_info_on, hid_drag_on, hid_tap_on, pasteboard_get_text_on,
    pasteboard_set_text_on,
};
use idevicetools::screenshot::save_screenshot_on;
use idevicetools::tunnel::{
    ddi_list, ddi_mount_developer, ddi_mount_personalized, ddi_unmount, remote_pair_usb,
    RsdTarget, DEFAULT_REMOTE_HOSTNAME,
};

use crate::cli::{Command, DdiCmd, JitCmd, LocationCmd, PsCmd, RecoveryCmd, RemoteCmd};

pub(crate) async fn run_rsd_and_recovery(
    cmd: Command,
    udid: Option<&str>,
    rsd_target: RsdTarget<'_>,
    json: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    match cmd {
        Command::Ddi { action } => match action {
            DdiCmd::List => {
                let items = ddi_list(udid).await?;
                println!("{}", serde_json::to_string_pretty(&items)?);
            }
            DdiCmd::Mount { dmg, signature } => {
                ddi_mount_developer(udid, &dmg, &signature).await?;
                println!("OK");
            }
            DdiCmd::MountPersonalized {
                dmg,
                trustcache,
                manifest,
            } => {
                ddi_mount_personalized(udid, &dmg, &trustcache, &manifest).await?;
                println!("OK");
            }
            DdiCmd::Unmount { mount_path } => {
                ddi_unmount(udid, &mount_path).await?;
                println!("OK");
            }
        },
        Command::Jit { action } => {
            let res = match action {
                JitCmd::App { bundle_id } => jit_enable_app_on(rsd_target, &bundle_id).await?,
                JitCmd::Pid { pid } => jit_enable_pid_on(rsd_target, pid).await?,
            };
            if json {
                println!("{}", serde_json::to_string_pretty(&res)?);
            } else {
                println!("JIT enabled for PID {}", res.pid);
            }
        }
        Command::Location { action } => match action {
            LocationCmd::Set {
                latitude,
                longitude,
                hold,
            } => {
                let h = if hold > 0 { Some(hold) } else { None };
                let res = location_set_on(rsd_target, latitude, longitude, h).await?;
                if json {
                    println!("{}", serde_json::to_string_pretty(&res)?);
                } else {
                    println!("Location set ({}): {}, {}", res.mode, latitude, longitude);
                }
            }
            LocationCmd::Clear => {
                let res = location_clear_on(rsd_target).await?;
                if json {
                    println!("{}", serde_json::to_string_pretty(&res)?);
                } else {
                    println!("Location cleared ({})", res.mode);
                }
            }
        },
        Command::Remote { action } => match action {
            RemoteCmd::PasteboardGet => {
                let pb = pasteboard_get_text_on(rsd_target).await?;
                if json {
                    println!("{}", serde_json::to_string_pretty(&pb)?);
                } else {
                    println!("{}", pb.text.unwrap_or_default());
                }
            }
            RemoteCmd::PasteboardSet { text } => {
                pasteboard_set_text_on(rsd_target, &text).await?;
                println!("OK");
            }
            RemoteCmd::DisplaySupport => {
                let info = display_support_info_on(rsd_target).await?;
                println!("{}", serde_json::to_string_pretty(&info)?);
            }
            RemoteCmd::DisplayStatus => {
                let st = display_status_on(rsd_target).await?;
                println!("{}", serde_json::to_string_pretty(&st)?);
            }
            RemoteCmd::DisplayStop => {
                display_stop_on(rsd_target).await?;
                println!("OK");
            }
            RemoteCmd::DisplayStream {
                out,
                display_id,
                seconds,
            } => {
                use std::io::Write;
                let mut file = if out == "-" {
                    None
                } else {
                    Some(std::fs::File::create(&out)?)
                };
                let max_dur = if seconds == 0 {
                    None
                } else {
                    Some(std::time::Duration::from_secs(seconds))
                };
                let stats = match rsd_target {
                    RsdTarget::Usb(u) => {
                        display_stream_hevc(u, display_id, max_dur, |chunk| {
                            if let Some(ref mut f) = file {
                                if f.write_all(chunk).is_err() {
                                    return false;
                                }
                            }
                            true
                        })
                        .await?
                    }
                    RsdTarget::Remote(r) => {
                        display_stream_hevc_remote(
                            r.host,
                            r.port,
                            r.pairing_file,
                            display_id,
                            max_dur,
                            |chunk| {
                                if let Some(ref mut f) = file {
                                    if f.write_all(chunk).is_err() {
                                        return false;
                                    }
                                }
                                true
                            },
                        )
                        .await?
                    }
                };
                if json {
                    println!("{}", serde_json::to_string_pretty(&stats)?);
                } else {
                    println!(
                        "rtp={} rtcp={} chunks={} bytes={} sps_pps={}",
                        stats.rtp_packets,
                        stats.rtcp_packets,
                        stats.hevc_chunks,
                        stats.hevc_bytes,
                        stats.has_parameter_sets
                    );
                }
            }
            RemoteCmd::PairUsb { pairing_file } => {
                remote_pair_usb(udid, &pairing_file, DEFAULT_REMOTE_HOSTNAME).await?;
                println!("OK");
            }
            RemoteCmd::DisplayStreamRemote {
                host,
                port,
                pairing_file,
                out,
                display_id,
                seconds,
            } => {
                use std::io::Write;
                let mut file = if out == "-" {
                    None
                } else {
                    Some(std::fs::File::create(&out)?)
                };
                let max_dur = if seconds == 0 {
                    None
                } else {
                    Some(std::time::Duration::from_secs(seconds))
                };
                let stats = display_stream_hevc_remote(
                    &host,
                    port,
                    &pairing_file,
                    display_id,
                    max_dur,
                    |chunk| {
                        if let Some(ref mut f) = file {
                            if f.write_all(chunk).is_err() {
                                return false;
                            }
                        }
                        true
                    },
                )
                .await?;
                if json {
                    println!("{}", serde_json::to_string_pretty(&stats)?);
                } else {
                    println!(
                        "rtp={} rtcp={} chunks={} bytes={} sps_pps={}",
                        stats.rtp_packets,
                        stats.rtcp_packets,
                        stats.hevc_chunks,
                        stats.hevc_bytes,
                        stats.has_parameter_sets
                    );
                }
            }
            RemoteCmd::Tap { x, y } => {
                hid_tap_on(rsd_target, x, y).await?;
                println!("OK");
            }
            RemoteCmd::Drag {
                x1,
                y1,
                x2,
                y2,
                steps,
                duration_ms,
            } => {
                hid_drag_on(rsd_target, x1, y1, x2, y2, steps, duration_ms).await?;
                println!("OK");
            }
        },
        Command::Recovery { action } => match action {
            RecoveryCmd::Enter => {
                enter_recovery(udid).await?;
                println!("OK");
            }
            RecoveryCmd::Info => {
                let info = recovery_info().await?;
                if json {
                    println!("{}", serde_json::to_string_pretty(&info)?);
                } else {
                    println!("Mode: {}", info.mode);
                    if let Some(ecid) = info.ecid {
                        println!("ECID: 0x{ecid:X}");
                    }
                    if let Some(cpid) = info.cpid {
                        println!("CPID: 0x{cpid:X}");
                    }
                    if let Some(bdid) = info.bdid {
                        println!("BDID: 0x{bdid:X}");
                    }
                }
            }
            RecoveryCmd::Exit => {
                exit_recovery().await?;
                println!("OK");
            }
            RecoveryCmd::Cmd { command } => {
                recovery_command(&command).await?;
                println!("OK");
            }
        },
        Command::Ps { action } => match action {
            PsCmd::List => {
                let procs = ps_list_on(rsd_target).await?;
                if json {
                    println!("{}", serde_json::to_string_pretty(&procs)?);
                } else {
                    for p in procs {
                        let tag = if p.is_application { "[app]" } else { "     " };
                        println!("{:>6}  {}  {}", p.pid, tag, p.name);
                    }
                }
            }
            PsCmd::Launch {
                bundle_id,
                kill_existing,
            } => {
                let res = ps_launch_on(rsd_target, &bundle_id, kill_existing).await?;
                if json {
                    println!("{}", serde_json::to_string_pretty(&res)?);
                } else {
                    println!("Launched {} (PID {})", res.bundle_id, res.pid);
                }
            }
            PsCmd::Kill { pid } => {
                ps_kill_on(rsd_target, pid).await?;
                println!("OK");
            }
        },
        Command::Sysmon { interval_ms, count } => {
            let samples = sysmon_sample_on(rsd_target, interval_ms, count).await?;
            println!("{}", serde_json::to_string_pretty(&samples)?);
        }
        Command::Screenshot { output } => {
            let n = save_screenshot_on(rsd_target, &output).await?;
            println!("Saved {n} bytes -> {output}");
        }
        _ => unreachable!("core command dispatched to run_rsd_and_recovery"),
    }
    Ok(())
}
