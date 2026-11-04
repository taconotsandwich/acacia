/* The C ABI between Acacia and a native plugin.
 *
 * A plugin exports its functions by name and describes itself once:
 *
 *     #include "acacia_plugin.h"
 *
 *     ACACIA_PLUGIN_API int32_t step(float dt) { ... }
 *
 *     static const acacia_plugin_export exports[] = {
 *         { "step", (acacia_plugin_fn)step, "status(f32)" },
 *     };
 *
 *     static const acacia_plugin_info info = {
 *         sizeof(acacia_plugin_info),
 *         ACACIA_PLUGIN_ABI,
 *         "my_physics",
 *         "1.0.0",
 *         exports,
 *         1,
 *         NULL,
 *         NULL,
 *     };
 *
 *     ACACIA_PLUGIN_ENTRY(my_physics) { return &info; }
 *
 * The name given to ACACIA_PLUGIN_ENTRY is the library's own: the file name
 * without its platform prefix and extension, so libmy_physics.so and
 * my_physics.dll both use my_physics.
 *
 * The entry returns static data and has no side effects. No exception or panic
 * may leave any function the engine calls.
 *
 * load runs once, before anything can call the plugin. Returning anything but
 * ACACIA_PLUGIN_OK refuses the plugin, reporting what it last gave set_error. A
 * refused plugin gets no unload. unload runs once, when nothing can reach the
 * library any more, just before it closes. During a hot reload, the new image's
 * load runs before the old image's unload.
 */

#ifndef ACACIA_PLUGIN_H
#define ACACIA_PLUGIN_H

#include <stddef.h>
#include <stdint.h>

#define ACACIA_PLUGIN_ABI 2

/* What load returns on success. Any other value refuses the plugin. */
#define ACACIA_PLUGIN_OK 0

#if defined(__cplusplus)
#define ACACIA_PLUGIN_LINKAGE extern "C"
#else
#define ACACIA_PLUGIN_LINKAGE
#endif

#if defined(_WIN32)
#define ACACIA_PLUGIN_API ACACIA_PLUGIN_LINKAGE __declspec(dllexport)
#else
#define ACACIA_PLUGIN_API ACACIA_PLUGIN_LINKAGE __attribute__((visibility("default")))
#endif

#if defined(__cplusplus)
extern "C" {
#endif

typedef void (*acacia_plugin_fn)(void);

typedef struct acacia_plugin_host {
    uint32_t struct_size;
    uint32_t abi_version;
    /* The named service at this version, or NULL if this host has none. */
    const void* (*get_service)(const char* name, uint32_t version);
    /* The message reported when load fails, or for C# to read after a call
     * into the plugin fails. Copied before this returns. */
    void (*set_error)(const char* message);
} acacia_plugin_host;

/* The logging service, version 1. Every host offers it. An unknown level logs
 * as ACACIA_LOG_INFO. */
#define ACACIA_LOG_SERVICE "acacia.log"
#define ACACIA_LOG_ERROR 0
#define ACACIA_LOG_WARN 1
#define ACACIA_LOG_INFO 2
#define ACACIA_LOG_DEBUG 3
#define ACACIA_LOG_TRACE 4

typedef struct acacia_log_v1 {
    void (*write)(int32_t level, const char* message);
} acacia_log_v1;

/* The profiler service, version 1. Absent in the import worker, and when the
 * engine was built without its profiler. Scopes nest per thread, so a scope ends
 * on the thread that began it. */
#define ACACIA_PROFILER_SERVICE "acacia.profiler"

typedef struct acacia_profiler_v1 {
    void (*begin_scope)(const char* name);
    void (*end_scope)(void);
} acacia_profiler_v1;

typedef struct acacia_plugin_export {
    const char* name;
    acacia_plugin_fn function;
    /* How to call it, such as "status(f32)". May be NULL. */
    const char* signature;
} acacia_plugin_export;

typedef struct acacia_plugin_info {
    uint32_t struct_size;
    uint32_t abi_version;
    const char* name;
    const char* version;
    const acacia_plugin_export* exports;
    size_t export_count;
    /* Both may be NULL. */
    int32_t (*load)(const acacia_plugin_host* host);
    void (*unload)(void);
} acacia_plugin_info;

#if defined(__cplusplus)
}
#endif

#define ACACIA_PLUGIN_ENTRY(library) \
    ACACIA_PLUGIN_API const acacia_plugin_info* acacia_plugin_entry_##library(void)

#endif
