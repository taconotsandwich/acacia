/* A plugin written in C against the public header, with nothing from Rust. */

#include "c_plugin_api.h"

static int32_t load_calls;

ACACIA_PLUGIN_API int32_t c_add(int32_t a, int32_t b) {
    return a + b;
}

ACACIA_PLUGIN_API int32_t c_plugin_load_calls(void) {
    return load_calls;
}

static int32_t c_plugin_load(const acacia_plugin_host* host) {
    const acacia_log_service* log = host->get_service(ACACIA_LOG_SERVICE, ACACIA_LOG_SERVICE_VERSION);
    if (host->struct_size < sizeof(acacia_plugin_host) ||
        host->abi_version != ACACIA_PLUGIN_ABI ||
        host->get_service("acacia.no_such_service", ACACIA_LOG_SERVICE_VERSION) != NULL ||
        log == NULL) {
        host->set_error("c_plugin got an unexpected host");
        return 1;
    }
    log->write(ACACIA_LOG_INFO, "c_plugin loaded");
    load_calls += 1;
    return ACACIA_PLUGIN_OK;
}

/* The layouts this header declares, for the host to compare with its own. */
ACACIA_PLUGIN_API size_t c_plugin_info_size(void) {
    return sizeof(acacia_plugin_info);
}

ACACIA_PLUGIN_API size_t c_plugin_export_size(void) {
    return sizeof(acacia_plugin_export);
}

ACACIA_PLUGIN_API size_t c_plugin_host_size(void) {
    return sizeof(acacia_plugin_host);
}

static const acacia_plugin_export exports[] = {
    C_PLUGIN_EXPORTS
};

static const acacia_plugin_info info = {
    sizeof(acacia_plugin_info),
    ACACIA_PLUGIN_ABI,
    "c_plugin",
    "1.2.3",
    exports,
    sizeof(exports) / sizeof(exports[0]),
    c_plugin_load,
    NULL,
};

ACACIA_PLUGIN_ENTRY(c_plugin) {
    return &info;
}
