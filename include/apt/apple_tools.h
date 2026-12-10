#ifndef APT_APPLE_TOOLS_H
#define APT_APPLE_TOOLS_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef enum {
    APT_OK = 0,
    APT_ERR_INVALID_ARG = -1,
    APT_ERR_NO_DEVICE = -2,
    APT_ERR_USBMUXD = -3,
    APT_ERR_PAIRING = -4,
    APT_ERR_SERVICE = -5,
    APT_ERR_IO = -6,
    APT_ERR_INTERNAL = -7,
} apt_err_t;

typedef enum {
    APT_POWER_RESTART = 0,
    APT_POWER_SHUTDOWN = 1,
    APT_POWER_SLEEP = 2,
    APT_POWER_RECOVERY = 3,
} apt_power_action_t;

typedef enum {
    APT_WALLPAPER_HOME = 0,
    APT_WALLPAPER_LOCK = 1,
} apt_wallpaper_kind_t;

/* Return false from callback to stop streaming early. */
typedef bool (*apt_syslog_cb)(const char *line, void *userdata);

/* Library version string (static, do not free). */
const char *apt_version(void);

/* Free any heap string returned via out_json or out_err. */
void apt_string_free(char *s);

/* Device discovery & pairing (udid == NULL selects first USB device). */
apt_err_t apt_list_devices_json(char **out_json, char **out_err);
apt_err_t apt_pair(const char *udid, char **out_err);
apt_err_t apt_unpair(const char *udid, char **out_err);

/* Device inspection, battery health, disk usage, lockdown & diagnostics. */
apt_err_t apt_inspect_json(const char *udid, char **out_json, char **out_err);
apt_err_t apt_battery_json(const char *udid, char **out_json, char **out_err);
apt_err_t apt_lockdown_get_json(const char *udid, const char *domain,
                                const char *key, char **out_json,
                                char **out_err);
apt_err_t apt_set_device_name(const char *udid, const char *new_name,
                              char **out_err);
/* keys_csv is a comma-separated list of MobileGestalt keys. */
apt_err_t apt_diag_mobilegestalt_json(const char *udid, const char *keys_csv,
                                      char **out_json, char **out_err);
apt_err_t apt_diag_ioregistry_json(const char *udid, const char *plane,
                                   const char *name, const char *entry_class,
                                   char **out_json, char **out_err);

/* File system (AFC when app_bundle_id == NULL, House Arrest otherwise). */
apt_err_t apt_fs_stat_json(const char *udid, const char *app_bundle_id,
                           const char *remote_path, char **out_json,
                           char **out_err);
apt_err_t apt_fs_ls_json(const char *udid, const char *app_bundle_id,
                         const char *remote_path, char **out_json,
                         char **out_err);
apt_err_t apt_fs_pull(const char *udid, const char *app_bundle_id,
                      const char *remote_path, const char *local_path,
                      char **out_err);
apt_err_t apt_fs_push(const char *udid, const char *app_bundle_id,
                      const char *local_path, const char *remote_path,
                      char **out_err);
apt_err_t apt_fs_mkdir(const char *udid, const char *app_bundle_id,
                       const char *remote_path, char **out_err);
apt_err_t apt_fs_rename(const char *udid, const char *app_bundle_id,
                        const char *src_path, const char *dst_path,
                        char **out_err);
apt_err_t apt_fs_rm(const char *udid, const char *app_bundle_id,
                    const char *remote_path, bool recursive, char **out_err);

/* Application & provisioning profile management. */
apt_err_t apt_app_list_json(const char *udid, const char *app_type,
                            char **out_json, char **out_err);
apt_err_t apt_app_install(const char *udid, const char *local_ipa_path,
                          char **out_err);
apt_err_t apt_app_uninstall(const char *udid, const char *bundle_id,
                            char **out_err);
apt_err_t apt_profiles_json(const char *udid, char **out_json, char **out_err);
apt_err_t apt_profile_install(const char *udid, const char *local_profile_path,
                              char **out_err);
apt_err_t apt_profile_remove(const char *udid, const char *profile_uuid,
                             char **out_err);

/* Crash reports (CrashReportCopyMobile + crashreportmover). */
apt_err_t apt_crash_flush(const char *udid, char **out_err);
apt_err_t apt_crash_ls_json(const char *udid, const char *dir_path,
                            char **out_json, char **out_err);
apt_err_t apt_crash_pull(const char *udid, const char *remote_path,
                         const char *local_path, char **out_err);
apt_err_t apt_crash_rm(const char *udid, const char *remote_path,
                       bool recursive, char **out_err);

/* SpringBoard services (app icons, wallpapers, orientation, icon layout). */
apt_err_t apt_sb_icon_png(const char *udid, const char *bundle_id,
                          const char *local_png_path, char **out_err);
apt_err_t apt_sb_wallpaper_png(const char *udid, apt_wallpaper_kind_t kind,
                               const char *local_png_path, char **out_err);
apt_err_t apt_sb_orientation_json(const char *udid, char **out_json,
                                  char **out_err);
apt_err_t apt_sb_icon_state_json(const char *udid, char **out_json,
                                 char **out_err);

/* Power & recovery actions. */
apt_err_t apt_power_action(const char *udid, apt_power_action_t action,
                           char **out_err);

/* Live syslog streaming (max_lines == 0 streams until callback returns false). */
apt_err_t apt_syslog_stream(const char *udid, const char *filter,
                            size_t max_lines, apt_syslog_cb cb, void *userdata,
                            char **out_err);

#ifdef __cplusplus
}
#endif

#endif /* APT_APPLE_TOOLS_H */
