use acacia_app::App;

use crate::coreclr_host::{shared_coreclr_engine_bridge_dll, shared_coreclr_host};
use crate::pending_scripts::attach_pending_managed_scripts_report;

struct ManagedNativeRuntimeResource {
    _runtime: acacia_scripting::hosting::nativeaot::NativeAotRuntime,
}

impl acacia_ecs::Resource for ManagedNativeRuntimeResource {}

struct ManagedCoreClrRuntimeResource {
    host: &'static acacia_scripting::hosting::bridge::CoreClrHost,
    engine_dll: std::path::PathBuf,
}

impl acacia_ecs::Resource for ManagedCoreClrRuntimeResource {}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ManagedPlayScriptReloadMode {
    Patch,
    Full,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ManagedPlayScriptReloadReport {
    pub mode: ManagedPlayScriptReloadMode,
    pub patch_requested_without_deltas: bool,
    pub detached_scripts: usize,
    pub reattached_scripts: usize,
}

pub(crate) fn load_managed_scripts(app: &mut App, data_dir: &std::path::Path) {
    let Some(scripts_dir) = data_dir.parent().map(|parent| parent.join("scripts")) else {
        return;
    };
    if !scripts_dir.exists() {
        return;
    }
    // A CoreCLR (JIT) build stages a `*.runtimeconfig.json` next to the managed
    // assembly. A self-contained desktop release additionally stages the entire
    // CoreCLR runtime here (libcoreclr/libhostfxr and the framework `.dylib`s);
    // those must never be mistaken for a NativeAOT managed-script library. So
    // when a runtime config is present, host via CoreCLR and skip the native
    // library scan entirely. NativeAOT targets (Android `.so`, iOS static link)
    // stage no runtime config and fall through to the native loader.
    if first_coreclr_runtime_config(&scripts_dir).is_some() {
        load_coreclr_scripts(app, &scripts_dir);
        return;
    }
    load_native_scripts(app, &scripts_dir);
}

fn load_native_scripts(app: &mut App, scripts_dir: &std::path::Path) -> bool {
    let Some((runtime_result, source)) = open_native_runtime(scripts_dir) else {
        return false;
    };

    let result = (|| -> Result<(), acacia_scripting::hosting::runtime::ScriptingError> {
        let runtime = runtime_result?;
        let (dispatcher, data_dispatcher) = {
            let Some(_world_guard) = acacia_scripting::ffi::world_ptr::enter_world_ptr(
                &mut app.world as *mut acacia_ecs::World,
            ) else {
                return Err(acacia_scripting::hosting::runtime::ScriptingError::LoadFailed(-1));
            };
            runtime.initialize()?
        };
        let play_dispatcher = runtime.play_dispatcher();
        app.world.insert_resource(dispatcher);
        app.world.insert_resource(data_dispatcher);
        app.world.insert_resource(play_dispatcher);
        // Wire the managed plugin-library (un)register hooks into the app so
        // `load_dylib_plugin` can notify the C# DllImport resolver. The hook
        // types are byte-identical aliases of `acacia_app`'s, so they assign
        // without a cast. Only the NativeAOT host wires this; the CoreCLR path
        // is out of scope for this commit.
        let (register, unregister) = runtime.plugin_library_hooks();
        app.world
            .insert_resource(acacia_app::app::PluginLibraryNotifier {
                register,
                unregister,
            });
        app.world
            .insert_resource(ManagedNativeRuntimeResource { _runtime: runtime });
        Ok(())
    })();

    match result {
        Ok(()) => {
            tracing::info!("loaded NativeAOT scripts from {source}");
            true
        }
        Err(err) => {
            tracing::error!("failed to load NativeAOT scripts: {err}");
            false
        }
    }
}

type NativeRuntimeLoad = (
    Result<
        acacia_scripting::hosting::nativeaot::NativeAotRuntime,
        acacia_scripting::hosting::runtime::ScriptingError,
    >,
    String,
);

/// Acquire the NativeAOT runtime for this platform along with a description of
/// where it came from. On most targets the managed runtime is a shared library
/// staged next to the scripts, so resolve and load it (returns `None` when no
/// such library is present). On iOS the managed runtime is statically linked
/// into the app binary - there is no app-private library to `dlopen` - so bind
/// directly to its exported entry points. The build only links such a binary
/// when the scripts were AOT-compiled, and the caller has already verified the
/// scripts directory exists, so the runtime is always available there.
#[cfg(not(target_os = "ios"))]
fn open_native_runtime(scripts_dir: &std::path::Path) -> Option<NativeRuntimeLoad> {
    let library = first_native_script_library(scripts_dir)?;
    let source = library.display().to_string();
    Some((
        acacia_scripting::hosting::nativeaot::NativeAotRuntime::load(&library),
        source,
    ))
}

#[cfg(target_os = "ios")]
fn open_native_runtime(_scripts_dir: &std::path::Path) -> Option<NativeRuntimeLoad> {
    Some((
        acacia_scripting::hosting::nativeaot::NativeAotRuntime::from_static(),
        "statically linked app binary".to_string(),
    ))
}

/// Load each configured native C-ABI plugin dylib from the data dir and, if a
/// file watcher could be created, start watching it for hot-reload.
///
/// Each `load_dylib_plugin` call notifies the scripting host's DllImport
/// resolver via the `PluginLibraryNotifier` resource installed by
/// `load_native_scripts`. A failed watcher does not block plugin loading; the
/// plugins are still loaded, just without hot-reload. The `DylibWatcher`
/// resource is only inserted when at least one watcher exists, which is what
/// makes `App::process_lib_reloads` live.
pub(crate) fn load_native_plugins(
    app: &mut App,
    data_dir: &std::path::Path,
    plugins: &std::collections::HashMap<String, String>,
) {
    if plugins.is_empty() {
        return;
    }

    let mut watcher = match acacia_dylib::LibWatcher::new() {
        Ok(watcher) => Some(watcher),
        Err(err) => {
            tracing::warn!(
                "failed to start native plugin watcher; loading without hot-reload: {err}"
            );
            None
        }
    };

    for (name, rel_path) in plugins {
        let path = data_dir.join(rel_path);
        match app.load_dylib_plugin(&path) {
            Ok(loaded) => {
                tracing::info!("loaded native plugin '{loaded}' from {}", path.display());
                if let Some(watcher) = watcher.as_mut() {
                    if let Err(err) = watcher.watch(&loaded, &path) {
                        tracing::warn!("failed to watch native plugin '{loaded}': {err}");
                    }
                }
            }
            Err(err) => {
                tracing::warn!(
                    "failed to load native plugin '{name}' from {}: {err}",
                    path.display()
                );
            }
        }
    }

    if let Some(watcher) = watcher {
        app.world
            .insert_resource(acacia_app::app::DylibWatcher(watcher));
    }
}

/// Register RELEASE static-linked native plugins with the scripting host.
///
/// Unlike `load_native_plugins`, there is nothing to `dlopen`: the plugin
/// archives were force-linked into the host executable by the CLI, so each
/// name is registered under the `@main` sentinel and resolved out of the host
/// process by the C# DllImport resolver.
pub(crate) fn register_static_native_plugins(app: &App, names: &[String]) {
    for name in names {
        app.register_static_native_plugin(name);
        tracing::info!("registered static native plugin '{name}'");
    }
}

fn load_coreclr_scripts(app: &mut App, scripts_dir: &std::path::Path) {
    let Some(runtime_config) = first_coreclr_runtime_config(scripts_dir) else {
        return;
    };
    let Some(assembly_stem) = coreclr_runtime_config_stem(&runtime_config) else {
        tracing::error!(
            "failed to determine CoreCLR assembly name from {}",
            runtime_config.display()
        );
        return;
    };
    let assembly = scripts_dir.join(format!("{assembly_stem}.dll"));
    let engine_dll = scripts_dir.join("Acacia.Engine.dll");

    let result = (|| -> Result<(), acacia_scripting::hosting::runtime::ScriptingError> {
        let host = shared_coreclr_host(&runtime_config)?;
        {
            let Some(_world_guard) = acacia_scripting::ffi::world_ptr::enter_world_ptr(
                &mut app.world as *mut acacia_ecs::World,
            ) else {
                return Err(acacia_scripting::hosting::runtime::ScriptingError::LoadFailed(-1));
            };
            host.initialize_project_assembly(&assembly)?;
        }
        let (dispatcher, data_dispatcher, play_dispatcher) =
            host.resolve_project_dispatchers(&assembly, &assembly_stem)?;
        app.world.insert_resource(dispatcher);
        app.world.insert_resource(data_dispatcher);
        app.world.insert_resource(play_dispatcher);
        app.world
            .insert_resource(ManagedCoreClrRuntimeResource { host, engine_dll });
        Ok(())
    })();

    match result {
        Ok(()) => tracing::info!("loaded CoreCLR scripts from {}", assembly.display()),
        Err(err) => tracing::error!("failed to load CoreCLR scripts: {err}"),
    }
}

/// Load CoreCLR managed scripts from a built `scripts_dir` into `app` and attach
/// the loaded world's pending managed scripts, for driving a headless play
/// session outside the normal runtime boot path (e.g. the editor play backend).
///
/// Returns `Ok(true)` when a managed runtime was loaded, `Ok(false)` when the
/// directory has no `*.runtimeconfig.json` (no managed code to run), and `Err`
/// on a load failure. [`acacia_scripting::ScriptingPlugin`] must already be
/// added to `app` so the resolved dispatchers are wired into the scheduler, and
/// the world must already be loaded so pending script fields exist to attach.
///
/// The CoreCLR runtime is process-global: only one managed play session can be
/// initialized per process, and all calls must occur on the same thread.
pub fn setup_managed_play(
    app: &mut App,
    scripts_dir: &std::path::Path,
) -> Result<bool, acacia_scripting::hosting::runtime::ScriptingError> {
    let Some(runtime_config) = first_coreclr_runtime_config(scripts_dir) else {
        return Ok(false);
    };
    let Some(assembly_stem) = coreclr_runtime_config_stem(&runtime_config) else {
        return Err(
            acacia_scripting::hosting::runtime::ScriptingError::AssemblyNotFound(
                runtime_config.display().to_string(),
            ),
        );
    };
    let assembly = scripts_dir.join(format!("{assembly_stem}.dll"));
    let engine_dll = scripts_dir.join("Acacia.Engine.dll");
    // Verify the managed assembly exists before initializing or reusing CoreCLR.
    // Returning `Ok(false)` keeps a missing/cleaned build retryable after the
    // caller runs Build Scripts.
    if !assembly.is_file() {
        return Ok(false);
    }
    if !engine_dll.is_file() {
        return Err(
            acacia_scripting::hosting::runtime::ScriptingError::AssemblyNotFound(
                engine_dll.display().to_string(),
            ),
        );
    }

    let host = shared_coreclr_host(&runtime_config)?;
    let engine_bridge_dll = shared_coreclr_engine_bridge_dll(&engine_dll)?;
    {
        let Some(_world_guard) = acacia_scripting::ffi::world_ptr::enter_world_ptr(
            &mut app.world as *mut acacia_ecs::World,
        ) else {
            return Err(acacia_scripting::hosting::runtime::ScriptingError::LoadFailed(-1));
        };
        if let Err(err) = host.initialize_gameplay_assembly(&engine_bridge_dll, &assembly) {
            if let Ok(detail) = std::env::var("ACACIA_MANAGED_PLAY_LOAD_ERROR") {
                let detail = detail.trim();
                if !detail.is_empty() {
                    return Err(
                        acacia_scripting::hosting::runtime::ScriptingError::ManagedLoadFailed(
                            detail.to_string(),
                        ),
                    );
                }
            }
            return Err(err);
        }
    }
    let (dispatcher, data_dispatcher) = host.resolve_dispatchers(&engine_bridge_dll)?;
    let play_dispatcher = host.resolve_play_dispatcher(&engine_bridge_dll)?;
    app.world.insert_resource(dispatcher);
    app.world.insert_resource(data_dispatcher);
    app.world.insert_resource(play_dispatcher);
    app.world.insert_resource(ManagedCoreClrRuntimeResource {
        host,
        engine_dll: engine_bridge_dll,
    });

    let attach = attach_pending_managed_scripts_report(&mut app.world);
    if attach.failed > 0 {
        let detail = if attach.failed_details.is_empty() {
            attach.attempted_names.join(", ")
        } else {
            attach.failed_details.join("; ")
        };
        return Err(
            acacia_scripting::hosting::runtime::ScriptingError::ManagedLoadFailed(format!(
                "failed to attach {}/{} authored managed script(s): {}",
                attach.failed, attach.attempted, detail
            )),
        );
    }
    Ok(true)
}

pub fn teardown_managed_play(world: &mut acacia_ecs::World) -> Result<usize, String> {
    let detached = detach_all_managed_scripts(world)?;
    let (host, engine_dll) = {
        let runtime = world
            .get_resource::<ManagedCoreClrRuntimeResource>()
            .ok_or_else(|| "no CoreCLR managed play runtime is loaded".to_string())?;
        (runtime.host, runtime.engine_dll.clone())
    };
    host.shutdown_gameplay_assembly(&engine_dll)
        .map_err(|err| format!("managed gameplay assembly shutdown failed: {err}"))?;
    Ok(detached)
}

pub fn reload_managed_play(
    world: &mut acacia_ecs::World,
) -> Result<ManagedPlayScriptReloadReport, String> {
    use acacia_scripting::hosting::reload::{ReloadCallbacks, ReloadMode};

    let (callbacks, mode, patch_requested_without_deltas, engine_dll) = {
        let runtime = world
            .get_resource::<ManagedCoreClrRuntimeResource>()
            .ok_or_else(|| "no CoreCLR managed play runtime is loaded".to_string())?;
        let callbacks = ReloadCallbacks::resolve(runtime.host.runtime(), &runtime.engine_dll)
            .map_err(|err| format!("failed to resolve script reload callbacks: {err}"))?;
        let raw_mode = unsafe { (callbacks.get_reload_mode)() };
        let reload_mode = match raw_mode {
            0 => ReloadMode::Patch,
            1 => ReloadMode::Full,
            other => {
                return Err(format!(
                    "managed reload mode returned invalid value {other}"
                ))
            }
        };
        let mode = match reload_mode {
            ReloadMode::Patch => ManagedPlayScriptReloadMode::Full,
            ReloadMode::Full => ManagedPlayScriptReloadMode::Full,
        };
        (
            callbacks,
            mode,
            reload_mode == ReloadMode::Patch,
            runtime.engine_dll.clone(),
        )
    };

    let mut serialized_ptr: *mut u8 = std::ptr::null_mut();
    let mut serialized_len: i32 = 0;
    let prepare = unsafe { (callbacks.prepare_for_reload)() };
    if prepare != 0 {
        return Err(format!("reload prepare failed with code {prepare}"));
    }
    let serialize = unsafe { (callbacks.serialize_all)(&mut serialized_ptr, &mut serialized_len) };
    if serialize != 0 {
        return Err(format!("reload serialize failed with code {serialize}"));
    }

    let detached_scripts = match detach_all_managed_scripts(world) {
        Ok(count) => count,
        Err(err) => {
            clear_serialized_reload_snapshot(&callbacks);
            return Err(err);
        }
    };

    let complete = unsafe { (callbacks.complete_reload)() };
    if complete != 0 {
        clear_serialized_reload_snapshot(&callbacks);
        return Err(format!("reload complete failed with code {complete}"));
    }

    {
        let runtime = world
            .get_resource::<ManagedCoreClrRuntimeResource>()
            .ok_or_else(|| "CoreCLR runtime was removed during script reload".to_string())?;
        let (dispatcher, data_dispatcher) = runtime
            .host
            .resolve_dispatchers(&engine_dll)
            .map_err(|err| format!("failed to re-resolve script dispatchers: {err}"))?;
        let play_dispatcher = runtime
            .host
            .resolve_play_dispatcher(&engine_dll)
            .map_err(|err| format!("failed to re-resolve play dispatcher: {err}"))?;
        world.insert_resource(dispatcher);
        world.insert_resource(data_dispatcher);
        world.insert_resource(play_dispatcher);
    }

    let attach = attach_pending_managed_scripts_report(world);
    if attach.failed > 0 {
        clear_serialized_reload_snapshot(&callbacks);
        return Err(format!(
            "script reload reattached {}/{} scripts; {} failed",
            attach.attached, attach.attempted, attach.failed
        ));
    }

    let deserialize = unsafe { (callbacks.deserialize_all)(serialized_ptr, serialized_len) };
    if deserialize != 0 {
        return Err(format!("reload deserialize failed with code {deserialize}"));
    }

    Ok(ManagedPlayScriptReloadReport {
        mode,
        patch_requested_without_deltas,
        detached_scripts,
        reattached_scripts: attach.attached,
    })
}

fn clear_serialized_reload_snapshot(
    callbacks: &acacia_scripting::hosting::reload::ReloadCallbacks,
) {
    unsafe {
        (callbacks.deserialize_all)(std::ptr::null(), 0);
    }
}

fn detach_all_managed_scripts(world: &mut acacia_ecs::World) -> Result<usize, String> {
    let slots = {
        let Some(script_types) = world.get_resource::<acacia_ecs::ScriptTypeMap>() else {
            return Ok(0);
        };
        let pairs: Vec<_> = script_types.iter_script_components().copied().collect();
        let mut slots = Vec::new();
        for (component_id, script_type_id) in pairs {
            for (entity, _) in world.iter_component_by_id(component_id) {
                let entity_bits = (entity.generation() as u64) << 32 | entity.index() as u64;
                slots.push((entity_bits, script_type_id.0));
            }
        }
        slots
    };

    if slots.is_empty() {
        if let Some(exit) = world
            .get_resource::<acacia_scripting::dispatch::ManagedPlayDispatcher>()
            .and_then(|play| play.exit)
        {
            unsafe { exit() };
        }
        return Ok(0);
    }

    let Some(_world_guard) =
        acacia_scripting::ffi::world_ptr::enter_world_ptr(world as *mut acacia_ecs::World)
    else {
        return Err("failed to enter world pointer while detaching managed scripts".to_string());
    };

    for (entity_bits, script_type_id) in &slots {
        let status = acacia_scripting::ffi::script::acacia_script_detach(
            acacia_scripting::types::FfiEntity(*entity_bits),
            acacia_scripting::types::FfiScriptTypeId(*script_type_id),
        );
        if status != acacia_scripting::StatusCode::Ok {
            return Err(format!(
                "failed to detach managed script entity={entity_bits:#x} type={script_type_id:#x}: {status:?}"
            ));
        }
    }

    if let Some(exit) = world
        .get_resource::<acacia_scripting::dispatch::ManagedPlayDispatcher>()
        .and_then(|play| play.exit)
    {
        unsafe { exit() };
    }

    Ok(slots.len())
}

/// Soname under which the Android bundler stages the managed NativeAOT
/// scripting library into the APK's `jniLibs/`. Must match the constant of the
/// same name in `acacia-cli`'s Android bundler. It is loaded by this bare name
/// so the dynamic linker resolves it from the read-only `nativeLibraryDir`.
#[cfg(target_os = "android")]
const ANDROID_MANAGED_SONAME: &str = "libacacia_managed_scripts.so";

// iOS statically links its managed NativeAOT scripts into the app binary, so
// there is no library file to scan for; the static loader binds them directly.
#[cfg(not(target_os = "ios"))]
fn first_native_script_library(scripts_dir: &std::path::Path) -> Option<std::path::PathBuf> {
    // Android: the managed library lives in the read-only `nativeLibraryDir`
    // (staged into the APK's `jniLibs/`), not the extracted, writable scripts
    // dir, because API 29+ refuses to `dlopen` executable code from app
    // storage. Load it by the fixed soname the bundler uses and let the dynamic
    // linker resolve it from `nativeLibraryDir`. `field_map.bin`, co-located in
    // the extracted scripts dir, marks a managed payload: it is only produced
    // when the project actually has scripts.
    #[cfg(target_os = "android")]
    {
        scripts_dir
            .join("field_map.bin")
            .exists()
            .then(|| std::path::PathBuf::from(ANDROID_MANAGED_SONAME))
    }

    #[cfg(not(target_os = "android"))]
    {
        let extension = native_script_extension();
        let mut files = collect_files(scripts_dir).ok()?;
        files.sort();
        files.into_iter().find(|path| {
            path.extension()
                .and_then(|value| value.to_str())
                .is_some_and(|value| value == extension)
        })
    }
}

fn first_coreclr_runtime_config(scripts_dir: &std::path::Path) -> Option<std::path::PathBuf> {
    let mut files = collect_files(scripts_dir).ok()?;
    files.sort();
    files.into_iter().find(|path| {
        path.file_name()
            .and_then(|value| value.to_str())
            .is_some_and(|value| value.ends_with(".runtimeconfig.json"))
    })
}

fn coreclr_runtime_config_stem(path: &std::path::Path) -> Option<String> {
    path.file_name()
        .and_then(|value| value.to_str())
        .and_then(|value| value.strip_suffix(".runtimeconfig.json"))
        .map(str::to_string)
}

#[cfg(target_os = "macos")]
fn native_script_extension() -> &'static str {
    "dylib"
}

#[cfg(target_os = "linux")]
fn native_script_extension() -> &'static str {
    "so"
}

#[cfg(target_os = "windows")]
fn native_script_extension() -> &'static str {
    "dll"
}

// Android resolves its managed library by soname rather than by scanning for a
// file extension (see `first_native_script_library`), so it needs no entry
// here; excluding it keeps this helper from compiling unused on that target.
#[cfg(not(any(
    target_os = "macos",
    target_os = "linux",
    target_os = "windows",
    target_os = "android",
    target_os = "ios"
)))]
fn native_script_extension() -> &'static str {
    "so"
}

fn collect_files(dir: &std::path::Path) -> Result<Vec<std::path::PathBuf>, std::io::Error> {
    let mut files = Vec::new();
    collect_files_inner(dir, &mut files)?;
    Ok(files)
}

fn collect_files_inner(
    dir: &std::path::Path,
    files: &mut Vec<std::path::PathBuf>,
) -> Result<(), std::io::Error> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            collect_files_inner(&path, files)?;
        } else {
            files.push(path);
        }
    }
    Ok(())
}
