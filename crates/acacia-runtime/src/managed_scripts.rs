use acacia_app::App;

use crate::coreclr_host::shared_coreclr_host;

mod native_plugins;
pub(crate) use native_plugins::{load_native_plugins, register_static_native_plugins};
mod play;
pub use play::{
    reload_managed_play, setup_managed_play, teardown_managed_play, ManagedPlayScriptReloadMode,
    ManagedPlayScriptReloadReport,
};

struct ManagedNativeRuntimeResource {
    _runtime: acacia_scripting::hosting::nativeaot::NativeAotRuntime,
}

impl acacia_ecs::Resource for ManagedNativeRuntimeResource {}

struct ManagedCoreClrRuntimeResource {
    host: &'static acacia_scripting::hosting::bridge::CoreClrHost,
    engine_dll: std::path::PathBuf,
}

impl acacia_ecs::Resource for ManagedCoreClrRuntimeResource {}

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
