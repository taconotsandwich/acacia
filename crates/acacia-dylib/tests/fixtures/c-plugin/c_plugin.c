/* A plugin written in C against the public header, with nothing from Rust. */

#include "acacia_plugin.h"

ACACIA_PLUGIN_API int32_t c_add(int32_t a, int32_t b) {
    return a + b;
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
    {"c_add", (acacia_plugin_fn)c_add, "i32(i32,i32)"},
};

static const acacia_plugin_info info = {
    sizeof(acacia_plugin_info),
    ACACIA_PLUGIN_ABI,
    "c_plugin",
    "1.2.3",
    exports,
    sizeof(exports) / sizeof(exports[0]),
    NULL,
    NULL,
};

ACACIA_PLUGIN_ENTRY(c_plugin) {
    return &info;
}
