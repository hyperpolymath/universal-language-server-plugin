/* SPDX-License-Identifier: MPL-2.0 */
/* Copyright (c) Jonathan D.A. Jewell <j.d.a.jewell@open.ac.uk> */
/* C ABI for the universal-language-server-plugin Zig FFI (ffi/zig/src/main.zig). */

#ifndef UNIVERSAL_LANGUAGE_SERVER_PLUGIN_H
#define UNIVERSAL_LANGUAGE_SERVER_PLUGIN_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct universal_language_server_plugin_handle
    universal_language_server_plugin_handle;

typedef enum {
    UNIVERSAL_LANGUAGE_SERVER_PLUGIN_OK = 0,
    UNIVERSAL_LANGUAGE_SERVER_PLUGIN_ERROR = 1,
    UNIVERSAL_LANGUAGE_SERVER_PLUGIN_INVALID_PARAM = 2,
    UNIVERSAL_LANGUAGE_SERVER_PLUGIN_OUT_OF_MEMORY = 3,
    UNIVERSAL_LANGUAGE_SERVER_PLUGIN_NULL_POINTER = 4
} universal_language_server_plugin_result;

universal_language_server_plugin_handle *universal_language_server_plugin_init(void);
void universal_language_server_plugin_free(universal_language_server_plugin_handle *handle);
universal_language_server_plugin_result universal_language_server_plugin_process(
    universal_language_server_plugin_handle *handle, uint32_t input);
const char *universal_language_server_plugin_get_string(
    universal_language_server_plugin_handle *handle);
void universal_language_server_plugin_free_string(const char *str);
universal_language_server_plugin_result universal_language_server_plugin_process_array(
    universal_language_server_plugin_handle *handle, const uint8_t *buffer, uint32_t len);
const char *universal_language_server_plugin_last_error(void);
const char *universal_language_server_plugin_version(void);
const char *universal_language_server_plugin_build_info(void);
uint32_t universal_language_server_plugin_is_initialized(
    universal_language_server_plugin_handle *handle);

#ifdef __cplusplus
}
#endif

#endif /* UNIVERSAL_LANGUAGE_SERVER_PLUGIN_H */
