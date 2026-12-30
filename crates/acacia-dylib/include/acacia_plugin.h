/* The C ABI between Acacia and a native plugin.
 *
 * A plugin exports its functions by name and describes itself once:
 *
 *     #include "acacia_plugin.h"
 *
 *     ACACIA_PLUGIN_API int32_t step(float dt) { ... }
 *
 *     static const acacia_plugin_export exports[] = {
 *         { "step", (acacia_plugin_fn)step, "i32(f32)" },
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
 * load runs before the old image's unload. In the editor process the old image's
 * unload runs first, and a plugin whose library did not change keeps running
 * through the reload. C# keeps a library it imported from mapped, so load can
 * find its static data as an earlier unload left it.
 */

#ifndef ACACIA_PLUGIN_H
#define ACACIA_PLUGIN_H

#include <stddef.h>
#include <stdint.h>

#define ACACIA_PLUGIN_ABI 0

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

/* The logging service. Every host offers it. An unknown level logs
 * as ACACIA_LOG_INFO. */
#define ACACIA_LOG_SERVICE "acacia.log"
#define ACACIA_LOG_SERVICE_VERSION 0
#define ACACIA_LOG_ERROR 0
#define ACACIA_LOG_WARN 1
#define ACACIA_LOG_INFO 2
#define ACACIA_LOG_DEBUG 3
#define ACACIA_LOG_TRACE 4

typedef struct acacia_log_service {
    void (*write)(int32_t level, const char* message);
} acacia_log_service;

/* The profiler service. Absent in the import worker, and when the
 * engine was built without its profiler. Scopes nest per thread, so a scope ends
 * on the thread that began it. */
#define ACACIA_PROFILER_SERVICE "acacia.profiler"
#define ACACIA_PROFILER_SERVICE_VERSION 0

typedef struct acacia_profiler_service {
    void (*begin_scope)(const char* name);
    void (*end_scope)(void);
    void (*counter)(const char* name, int64_t delta);
    void (*gauge)(const char* name, double value);
} acacia_profiler_service;

/* The editor service. Only the editor process offers it, for plugins
 * that set editor = true, so a plugin that also runs in a game finds NULL there.
 * Each call returns ACACIA_PLUGIN_OK or ACACIA_EDITOR_FAILED, and works only on
 * the editor's main thread. */
#define ACACIA_EDITOR_SERVICE "acacia.editor"
#define ACACIA_EDITOR_SERVICE_VERSION 0
#define ACACIA_EDITOR_FAILED (-1)

typedef void (*acacia_editor_event_fn)(const char* event_json, void* user);
typedef void (*acacia_editor_command_fn)(void* user);

typedef struct acacia_editor_service {
    /* During load only. Calls callback with every event of kind, as JSON valid
     * during the call, until the plugin unloads. The kinds are playModeChanged,
     * worldChanged, hierarchyChanged, selectionChanged, undoChanged,
     * terrain2dPointSelectionChanged, tilemapBrushChanged, buildStarted,
     * buildFinished, assetsChanged, consoleEntryReceived and
     * profilerFrameReceived. Event JSON fields:
     *   worldChanged: previousPath (string or null), currentPath (string or null)
     *   hierarchyChanged: added, removed, modified (arrays of node id strings)
     *   undoChanged: canUndo, canRedo (bool), nextUndoLabel, nextRedoLabel
     *                (string or null)
     * A failure reports why through set_error. */
    int32_t (*subscribe)(const char* kind, acacia_editor_event_fn callback, void* user);
    /* During load only. Adds a command, with a menu item when menu_path is not
     * NULL. A failure reports why through set_error. */
    int32_t (*add_command)(
        const char* id,
        const char* menu_path,
        acacia_editor_command_fn run,
        void* user);
    /* From an event or a command, not during load or unload. Calls an editor API
     * with a JSON object of arguments, or NULL for none. out_json receives the
     * result as JSON or, on failure, the reason, valid until the next call on this
     * thread. */
    int32_t (*call)(const char* api, const char* arguments_json, const char** out_json);
} acacia_editor_service;

typedef struct acacia_plugin_export {
    const char* name;
    acacia_plugin_fn function;
    /* How to call it, as acacia-bindgen writes it from the plugin's API file,
     * such as "i32(f32)". Generated bindings refuse to call an export whose
     * signature is NULL or another. */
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
