use acacia_app::App;

pub(super) struct ManagedNativeRuntimeResource {
    _runtime: acacia_scripting::hosting::nativeaot::NativeAotRuntime,
}

impl acacia_ecs::Resource for ManagedNativeRuntimeResource {}

pub(super) fn load_native_scripts(app: &mut App, scripts_dir: &std::path::Path) -> bool {
    // `acacia_managed_init` loads the paired ECS field map, but the managed
    // probe list cannot see every staged layout: NativeAOT has no
    // `Assembly.Location`, and the macOS .app bundle stages scripts in
    // `Contents/Resources/scripts`, away from `AppContext.BaseDirectory`
    // (`Contents/MacOS`). The host knows the staged directory exactly, so
    // export the authoritative path before initialization -- the same
    // mechanism editor play uses, and the same host-exports-path pattern as
    // Android's `ACACIA_DATA_DIR`. An existing value stays authoritative.
    let field_map = scripts_dir.join("field_map.bin");
    if field_map.exists() && std::env::var_os("ACACIA_MANAGED_FIELD_MAP_PATH").is_none() {
        std::env::set_var("ACACIA_MANAGED_FIELD_MAP_PATH", &field_map);
    }
    let Some((runtime_result, source)) = open_native_runtime(scripts_dir) else {
        return false;
    };
    let runtime = match runtime_result {
        Ok(runtime) => runtime,
        Err(error) => {
            tracing::error!("failed to load NativeAOT scripts: {error}");
            return false;
        }
    };
    if let Err(error) = runtime.validate_abi() {
        tracing::error!("failed to validate NativeAOT scripts: {error}");
        return false;
    }
    let owner = match super::play::begin_managed_play_session() {
        Ok(owner) => owner,
        Err(error) => {
            tracing::error!("failed to begin NativeAOT managed play session: {error}");
            return false;
        }
    };
    app.world
        .insert_resource(super::play::ManagedPlaySessionOwner(owner));
    super::play::register_packaged_managed_play_shutdown(app);

    let play_dispatcher = runtime.play_dispatcher();
    let (register, unregister) = runtime.plugin_library_hooks();
    app.world.insert_resource(play_dispatcher);
    app.world
        .insert_resource(ManagedNativeRuntimeResource { _runtime: runtime });

    let Some(_world_guard) =
        acacia_scripting::ffi::world_ptr::enter_world_ptr(&mut app.world as *mut acacia_ecs::World)
    else {
        app.world
            .remove_resource::<acacia_scripting::dispatch::ManagedPlayDispatcher>();
        app.world.remove_resource::<ManagedNativeRuntimeResource>();
        super::play::cancel_managed_play_session_start(&mut app.world, owner);
        tracing::error!("failed to load NativeAOT scripts: world pointer is unavailable");
        return false;
    };
    if let Err(error) = super::play::activate_managed_play_generation(&app.world) {
        drop(_world_guard);
        let cleanup = super::play::teardown_managed_play(&mut app.world);
        if cleanup.is_ok() {
            app.world
                .remove_resource::<acacia_scripting::dispatch::ManagedPlayDispatcher>();
            app.world.remove_resource::<ManagedNativeRuntimeResource>();
        }
        tracing::error!(
            "failed to activate NativeAOT managed play generation: {error}{}",
            cleanup
                .err()
                .map(|cleanup_error| format!("; cleanup failed: {cleanup_error}"))
                .unwrap_or_default()
        );
        return false;
    }

    let initialization = app
        .world
        .resource::<ManagedNativeRuntimeResource>()
        ._runtime
        .initialize();
    drop(_world_guard);
    let (dispatcher, data_dispatcher) = match initialization {
        Ok(dispatchers) => dispatchers,
        Err(error) => {
            let cleanup = super::play::teardown_managed_play(&mut app.world);
            if cleanup.is_ok() {
                app.world
                    .remove_resource::<acacia_scripting::dispatch::ManagedPlayDispatcher>();
                app.world.remove_resource::<ManagedNativeRuntimeResource>();
            }
            tracing::error!(
                "failed to initialize NativeAOT scripts: {error}{}",
                cleanup
                    .err()
                    .map(|cleanup_error| format!("; cleanup failed: {cleanup_error}"))
                    .unwrap_or_default()
            );
            return false;
        }
    };
    app.world.insert_resource(dispatcher);
    app.world.insert_resource(data_dispatcher);
    app.world
        .insert_resource(acacia_app::app::PluginLibraryNotifier {
            register,
            unregister,
        });
    acacia_scripting::reconcile_managed_lifecycle_graph(app);
    tracing::info!("loaded NativeAOT scripts from {source}");
    true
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
    // linker resolve it from `nativeLibraryDir`. The paired `field_map.bin` and
    // `behavior_manifest.json` in the extracted scripts dir mark a managed
    // payload: they are only produced when the project actually has scripts.
    #[cfg(target_os = "android")]
    {
        (scripts_dir.join("field_map.bin").exists()
            || scripts_dir.join("behavior_manifest.json").exists())
        .then(|| std::path::PathBuf::from(ANDROID_MANAGED_SONAME))
    }

    #[cfg(not(target_os = "android"))]
    {
        let extension = native_script_extension();
        let mut files = super::collect_files(scripts_dir).ok()?;
        files.sort();
        files.into_iter().find(|path| {
            path.extension()
                .and_then(|value| value.to_str())
                .is_some_and(|value| value == extension)
        })
    }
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
