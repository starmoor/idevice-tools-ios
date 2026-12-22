#ifndef IDT_IDEVICE_TOOLS_H
#define IDT_IDEVICE_TOOLS_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef enum {
    IDT_OK = 0,
    IDT_ERR_INVALID_ARG = -1,
    IDT_ERR_NO_DEVICE = -2,
    IDT_ERR_USBMUXD = -3,
    IDT_ERR_PAIRING = -4,
    IDT_ERR_SERVICE = -5,
    IDT_ERR_IO = -6,
    IDT_ERR_INTERNAL = -7,
} idt_err_t;

typedef enum {
    IDT_POWER_RESTART = 0,
    IDT_POWER_SHUTDOWN = 1,
    IDT_POWER_SLEEP = 2,
    IDT_POWER_RECOVERY = 3,
} idt_power_action_t;

typedef enum {
    IDT_WALLPAPER_HOME = 0,
    IDT_WALLPAPER_LOCK = 1,
} idt_wallpaper_kind_t;

typedef enum {
    IDT_DEVMODE_REVEAL = 0,
    IDT_DEVMODE_ENABLE = 1,
    IDT_DEVMODE_ACCEPT = 2,
} idt_devmode_action_t;

/* Return false from callback to stop streaming early. */
typedef bool (*idt_syslog_cb)(const char *line, void *userdata);

/* Library version string (static, do not free). */
const char *idt_version(void);

/* Free any heap string returned via out_json or out_err. */
void idt_string_free(char *s);

/* Device discovery & pairing.
 * Target string conventions for `udid` across all APIs below:
 *   - NULL or ""                                      : first USB device via usbmuxd
 *   - "<UDID>"                                        : specific device via usbmuxd (USB preferred)
 *   - "tcp://<ip>?pairing=<path>"                     : direct Wi-Fi Lockdown (no usbmuxd; Lockdown/AFC/App/Crash/Syslog/DDI)
 *   - "rsd://<host>[:<port>]?pairing=<path>[&hostname=<name>]" : direct Wi-Fi/Tailscale CoreDevice RSD via remote_pairing (port defaults to 49152)
 */
idt_err_t idt_list_devices_json(char **out_json, char **out_err);
/* Discover Apple devices on the local network via mDNS/Bonjour (_remotepairing._tcp & _apple-mobdev2._tcp).
 * timeout_ms == 0 defaults to 1500 ms. */
idt_err_t idt_discover_lan_json(uint32_t timeout_ms, char **out_json,
                                char **out_err);
idt_err_t idt_pair(const char *udid, char **out_err);
idt_err_t idt_unpair(const char *udid, char **out_err);

/* Device inspection, battery health, disk usage, lockdown & diagnostics. */
idt_err_t idt_inspect_json(const char *udid, char **out_json, char **out_err);
idt_err_t idt_battery_json(const char *udid, char **out_json, char **out_err);
idt_err_t idt_lockdown_get_json(const char *udid, const char *domain,
                                const char *key, char **out_json,
                                char **out_err);
idt_err_t idt_set_device_name(const char *udid, const char *new_name,
                              char **out_err);
/* keys_csv is a comma-separated list of MobileGestalt keys. */
idt_err_t idt_diag_mobilegestalt_json(const char *udid, const char *keys_csv,
                                      char **out_json, char **out_err);
idt_err_t idt_diag_ioregistry_json(const char *udid, const char *plane,
                                   const char *name, const char *entry_class,
                                   char **out_json, char **out_err);

/* File system (AFC when app_bundle_id == NULL, House Arrest otherwise). */
idt_err_t idt_fs_stat_json(const char *udid, const char *app_bundle_id,
                           const char *remote_path, char **out_json,
                           char **out_err);
idt_err_t idt_fs_ls_json(const char *udid, const char *app_bundle_id,
                         const char *remote_path, char **out_json,
                         char **out_err);
idt_err_t idt_fs_pull(const char *udid, const char *app_bundle_id,
                      const char *remote_path, const char *local_path,
                      char **out_err);
idt_err_t idt_fs_push(const char *udid, const char *app_bundle_id,
                      const char *local_path, const char *remote_path,
                      char **out_err);
idt_err_t idt_fs_mkdir(const char *udid, const char *app_bundle_id,
                       const char *remote_path, char **out_err);
idt_err_t idt_fs_rename(const char *udid, const char *app_bundle_id,
                        const char *src_path, const char *dst_path,
                        char **out_err);
idt_err_t idt_fs_rm(const char *udid, const char *app_bundle_id,
                    const char *remote_path, bool recursive, char **out_err);

/* Application & provisioning profile management. */
idt_err_t idt_app_list_json(const char *udid, const char *app_type,
                            char **out_json, char **out_err);
idt_err_t idt_app_install(const char *udid, const char *local_ipa_path,
                          char **out_err);
idt_err_t idt_app_uninstall(const char *udid, const char *bundle_id,
                            char **out_err);
idt_err_t idt_profiles_json(const char *udid, char **out_json, char **out_err);
idt_err_t idt_profile_install(const char *udid, const char *local_profile_path,
                              char **out_err);
idt_err_t idt_profile_remove(const char *udid, const char *profile_uuid,
                             char **out_err);

/* Crash reports (CrashReportCopyMobile + crashreportmover). */
idt_err_t idt_crash_flush(const char *udid, char **out_err);
idt_err_t idt_crash_ls_json(const char *udid, const char *dir_path,
                            char **out_json, char **out_err);
idt_err_t idt_crash_pull(const char *udid, const char *remote_path,
                         const char *local_path, char **out_err);
idt_err_t idt_crash_rm(const char *udid, const char *remote_path,
                       bool recursive, char **out_err);

/* SpringBoard services (app icons, wallpapers, orientation, icon layout). */
idt_err_t idt_sb_icon_png(const char *udid, const char *bundle_id,
                          const char *local_png_path, char **out_err);
idt_err_t idt_sb_wallpaper_png(const char *udid, idt_wallpaper_kind_t kind,
                               const char *local_png_path, char **out_err);
idt_err_t idt_sb_orientation_json(const char *udid, char **out_json,
                                  char **out_err);
idt_err_t idt_sb_icon_state_json(const char *udid, char **out_json,
                                 char **out_err);

/* Power & recovery actions. */
idt_err_t idt_power_action(const char *udid, idt_power_action_t action,
                           char **out_err);

/* Developer mode (AMFI over lockdownd). */
idt_err_t idt_devmode_status_json(const char *udid, char **out_json,
                                  char **out_err);
idt_err_t idt_devmode_action(const char *udid, idt_devmode_action_t action,
                             char **out_err);

/* Developer Disk Image (classic <=iOS 16 & personalized iOS 17+ via TSS). */
idt_err_t idt_ddi_list_json(const char *udid, char **out_json, char **out_err);
idt_err_t idt_ddi_mount_developer(const char *udid, const char *dmg_path,
                                  const char *sig_path, char **out_err);
idt_err_t idt_ddi_mount_personalized(const char *udid, const char *dmg_path,
                                     const char *trustcache_path,
                                     const char *manifest_path,
                                     char **out_err);
idt_err_t idt_ddi_unmount(const char *udid, const char *mount_path,
                          char **out_err);

/* JIT enablement over RSD (DVT ProcessControl + debugproxy). */
idt_err_t idt_jit_enable_app_json(const char *udid, const char *bundle_id,
                                  char **out_json, char **out_err);
idt_err_t idt_jit_enable_pid_json(const char *udid, uint64_t pid,
                                  char **out_json, char **out_err);

/* Simulated GPS location (lockdown <=iOS 16 / RSD DVT iOS 17+). */
idt_err_t idt_location_set_json(const char *udid, double latitude,
                                double longitude, uint64_t hold_secs,
                                char **out_json, char **out_err);
idt_err_t idt_location_clear_json(const char *udid, char **out_json,
                                  char **out_err);

/* Remote control (CoreDevice displayservice, HID, pasteboard over RSD). */
idt_err_t idt_pasteboard_get_json(const char *udid, char **out_json,
                                  char **out_err);
idt_err_t idt_pasteboard_set_text(const char *udid, const char *text,
                                  char **out_err);
idt_err_t idt_display_support_json(const char *udid, char **out_json,
                                   char **out_err);
idt_err_t idt_display_status_json(const char *udid, char **out_json,
                                  char **out_err);
idt_err_t idt_display_stop(const char *udid, char **out_err);

typedef int (*idt_display_frame_cb_t)(const uint8_t *data, size_t len,
                                      void *user_data);

/* Streams Annex-B HEVC video over CoreDevice displayservice.
 * max_seconds == 0 streams until callback returns 0. */
idt_err_t idt_display_stream_hevc(const char *udid, int64_t display_id,
                                  uint32_t max_seconds,
                                  idt_display_frame_cb_t cb, void *user_data,
                                  char **out_stats_json, char **out_err);
idt_err_t idt_hid_tap(const char *udid, uint16_t x, uint16_t y,
                      char **out_err);
idt_err_t idt_hid_drag(const char *udid, uint16_t x1, uint16_t y1,
                       uint16_t x2, uint16_t y2, uint32_t steps,
                       uint64_t duration_ms, char **out_err);

/* Recovery / DFU mode over raw USB (dynamically loads libusb-1.0.0.dylib). */
idt_err_t idt_recovery_info_json(char **out_json, char **out_err);
idt_err_t idt_recovery_exit(char **out_err);
idt_err_t idt_recovery_cmd(const char *command, char **out_err);

/* Process management & sysmontap over DVT RSD. */
idt_err_t idt_ps_list_json(const char *udid, char **out_json, char **out_err);
idt_err_t idt_ps_launch_json(const char *udid, const char *bundle_id,
                             bool kill_existing, char **out_json,
                             char **out_err);
idt_err_t idt_ps_kill(const char *udid, uint64_t pid, char **out_err);
idt_err_t idt_sysmon_sample_json(const char *udid, uint32_t interval_ms,
                                 size_t count, char **out_json,
                                 char **out_err);

/* Lossless screenshot (DVT RSD on iOS 17+, screenshotr on <=iOS 16). */
idt_err_t idt_screenshot_save(const char *udid, const char *local_path,
                              char **out_err);

/* Wireless debugging & .mobiledevicepairing export via lockdownd/usbmuxd. */
idt_err_t idt_wifi_debug_set(const char *udid, bool enabled, char **out_err);
idt_err_t idt_pair_export(const char *udid, const char *local_path,
                          char **out_err);
/* Local wireless device store (pairing records & saved hosts under $IDEVICE_TOOLS_DIR or ~/.config/idevice-tools). */
idt_err_t idt_wireless_setup_json(const char *udid, const char *alias,
                                  const char *host, char **out_json,
                                  char **out_err);
idt_err_t idt_wireless_list_json(char **out_json, char **out_err);
idt_err_t idt_wireless_set_host(const char *id_or_alias, const char *host,
                                uint16_t port, char **out_err);
idt_err_t idt_wireless_forget(const char *id_or_alias, char **out_err);
/* Pair over USB lockdown (com.apple.dt.remotepairingdeviced.lockdown) and save
 * an RpPairingFile for subsequent Wi-Fi / Tailscale remote_pairing RSD connections.
 * hostname == NULL defaults to "idevice-tools". */
idt_err_t idt_remote_pair_usb(const char *udid, const char *pairing_file_path,
                              const char *hostname, char **out_err);
/* Stream Annex-B HEVC video over TCP/IP (Wi-Fi LAN or Tailscale) using remote_pairing.
 * port == 0 defaults to 49152; max_seconds == 0 streams until callback returns 0. */
idt_err_t idt_display_stream_hevc_remote(const char *host, uint16_t port,
                                         const char *pairing_file,
                                         int64_t display_id,
                                         uint32_t max_seconds,
                                         idt_display_frame_cb_t cb,
                                         void *user_data,
                                         char **out_stats_json,
                                         char **out_err);

/* Structured OSLog streaming (os_trace_relay) & Darwin notifications (notification_proxy). */
idt_err_t idt_trace_pids_json(const char *udid, char **out_json, char **out_err);
idt_err_t idt_trace_stream_json(const char *udid, int64_t pid, const char *filter,
                                size_t max_lines, idt_syslog_cb cb, void *userdata,
                                char **out_err);
idt_err_t idt_notify_post(const char *udid, const char *name, char **out_err);
idt_err_t idt_notify_observe(const char *udid, const char *names_csv,
                             size_t max_events, idt_syslog_cb cb, void *userdata,
                             char **out_err);

/* Live syslog streaming (max_lines == 0 streams until callback returns false). */
idt_err_t idt_syslog_stream(const char *udid, const char *filter,
                            size_t max_lines, idt_syslog_cb cb, void *userdata,
                            char **out_err);

#ifdef __cplusplus
}
#endif

#endif /* IDT_IDEVICE_TOOLS_H */
