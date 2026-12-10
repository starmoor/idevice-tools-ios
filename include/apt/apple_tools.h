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

/* Device inspection, battery health & disk usage. */
apt_err_t apt_inspect_json(const char *udid, char **out_json, char **out_err);
apt_err_t apt_battery_json(const char *udid, char **out_json, char **out_err);

/* File system (AFC when app_bundle_id == NULL, House Arrest documents otherwise). */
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
