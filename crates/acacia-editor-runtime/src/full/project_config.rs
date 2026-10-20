use std::path::Path;

use acacia_app::App;
use acacia_editor_play::PlayError;
#[cfg(feature = "editor-package-acacia-compute")]
use acacia_gpu::GpuComputePlugin;
#[cfg(feature = "editor-package-acacia-rendering")]
use acacia_gpu::GpuPlugin;
use acacia_paths::AcaciaPaths;
#[cfg(feature = "editor-package-acacia-physics3d")]
use acacia_physics3d_rapier::PhysicsPlugin3D;
use acacia_project::bundle_staging::{host_platform_token, stage_editor_play_native_payload};
#[cfg(feature = "editor-package-acacia-persistence")]
use acacia_project::manifest::load_persistence_settings;
#[cfg(feature = "editor-package-acacia-rendering")]
use acacia_project::manifest::{GraphicsDevicePreference, GraphicsSoftwareAdapterPolicy};
use acacia_project::manifest::{ManifestError, ProjectManifest};
use acacia_project::native_plugins::ResolvedNativePlugin;
use acacia_scripting_ffi::ffi::application::editor_play_native_payload_dir;

/// Whether a built managed script assembly is present to load.
pub(super) fn scripts_dir_has_runtime_config(dir: &Path) -> bool {
    std::fs::read_dir(dir)
        .map(|entries| {
            entries.flatten().any(|entry| {
                entry
                    .file_name()
                    .to_str()
                    .is_some_and(|name| name.ends_with(".runtimeconfig.json"))
            })
        })
        .unwrap_or(false)
}

/// Load a project manifest for editor play, treating missing manifests as empty
/// package declarations for tests and scratch projects.
fn load_manifest(project_root: &Path, context: &str) -> Result<ProjectManifest, PlayError> {
    let manifest = match ProjectManifest::load(project_root) {
        Ok(manifest) => manifest,
        Err(ManifestError::NotFound(_)) => ProjectManifest::default(),
        Err(err) => {
            return Err(PlayError::backend(format!(
                "failed to load project manifest for {context}: {err}"
            )));
        }
    };
    Ok(manifest)
}

/// The engine packages the project enables, with every package they require.
#[cfg(feature = "editor-package-acacia-rendering")]
pub(super) fn engine_packages(project_root: &Path) -> Result<Vec<String>, PlayError> {
    let manifest = load_manifest(project_root, "the player's packages")?;
    let packages = manifest.resolve_engine_packages().map_err(|error| {
        PlayError::backend(format!("failed to resolve the player's packages: {error}"))
    })?;
    Ok(packages.enabled().to_vec())
}

pub(super) fn configure_fixed_timestep(
    app: &mut App,
    project_root: &Path,
) -> Result<(), PlayError> {
    let manifest = load_manifest(project_root, "the play-mode clock")?;
    let packages = manifest.resolve_engine_packages().map_err(|error| {
        PlayError::backend(format!(
            "failed to resolve play-mode clock packages: {error}"
        ))
    })?;
    acacia_runtime::configure_fixed_timestep(app, packages.enabled()).map_err(PlayError::backend)
}

/// Serve the project's imported assets to `app`, which already carries an
/// asset server, from the import store the editor writes.
pub(super) fn mount_project_imports(app: &mut App, project_root: &Path) -> Result<(), PlayError> {
    acacia_loader::development::mount_project_imports(
        app.world.resource_mut::<acacia_loader::AssetServer>(),
        std::sync::Arc::new(
            acacia_asset::ProjectImportStore::open(project_root).map_err(|error| {
                PlayError::backend(format!("failed to open Play imports: {error}"))
            })?,
        ),
        acacia_asset::ImportTarget::editor(),
    )
    .map_err(|error| PlayError::backend(format!("failed to mount imported Play assets: {error}")))
}

/// Mirror the project's `[bundle]` declarations into the editor-play native
/// payload directory before the play world boots.
///
/// A packaged player finds its declared dylibs and resources inside its own app
/// bundle. Under editor play the process is the editor, which has no such
/// bundle, so the same files are staged into the project's editor state
/// directory and `Application.NativeLibraryDirectory` points there instead.
/// Without this a script that loads a native library works in the shipped game
/// and fails on Play.
pub(super) fn stage_native_payload(
    project_root: &Path,
    user_paths: &AcaciaPaths,
) -> Result<(), PlayError> {
    let manifest = load_manifest(project_root, "the play-mode native payload")?;
    let payload_dir = editor_play_native_payload_dir(user_paths, project_root);
    stage_editor_play_native_payload(
        project_root,
        &manifest.bundle,
        host_platform_token(),
        &payload_dir,
    )
    .map_err(|error| {
        PlayError::backend(format!(
            "failed to stage the play-mode native payload into {}: {error}",
            payload_dir.display()
        ))
    })
}

#[cfg(feature = "editor-package-acacia-rendering")]
pub(super) fn graphics_config(
    project_root: &Path,
) -> Result<acacia_gpu::GraphicsConfig, PlayError> {
    let graphics = load_manifest(project_root, "graphics")?.graphics;
    Ok(acacia_gpu::GraphicsConfig {
        adapter: acacia_gpu::AdapterSelection {
            preference: match graphics.device_preference {
                GraphicsDevicePreference::Auto => acacia_gpu::DevicePreference::Auto,
                GraphicsDevicePreference::Performance => acacia_gpu::DevicePreference::Performance,
                GraphicsDevicePreference::Efficiency => acacia_gpu::DevicePreference::Efficiency,
            },
            software: match graphics.software_adapter {
                GraphicsSoftwareAdapterPolicy::Forbid => acacia_gpu::SoftwareAdapterPolicy::Forbid,
                GraphicsSoftwareAdapterPolicy::Require => {
                    acacia_gpu::SoftwareAdapterPolicy::Require
                }
            },
        },
        ..acacia_gpu::GraphicsConfig::default()
    })
}

/// Apply runtime packages declared by the source project manifest before
/// loading the authored world. This mirrors `acacia build`'s explicit
/// `[engine.packages]` model for editor play.
pub(super) fn apply_engine_packages(_app: &mut App, project_root: &Path) -> Result<(), PlayError> {
    let manifest = load_manifest(project_root, "play mode")?;
    let packages = manifest.resolve_engine_packages().map_err(|err| {
        PlayError::backend(format!(
            "failed to resolve engine packages for play mode: {err}"
        ))
    })?;
    let _ = &packages;
    #[cfg(feature = "editor-package-acacia-rendering")]
    if packages.contains("acacia-rendering") {
        if _app
            .world
            .get_resource::<acacia_gpu::GraphicsConfig>()
            .is_none()
        {
            #[allow(unused_mut)]
            let mut config = graphics_config(project_root)?;
            #[cfg(test)]
            if manifest.graphics.software_adapter != GraphicsSoftwareAdapterPolicy::Require {
                config.adapter.software = acacia_gpu::test_helpers::gpu_test_adapter_policy();
            }
            _app.add_resource(config);
        }
        // Without this every play-mode test opens its own backend device, and
        // this suite runs with libtest at its default width, so on a many-core
        // host dozens of device create and destroy pairs overlap and fault the
        // Vulkan loader while it walks its device list. The shared master opens
        // once per process and already carries the exit teardown that drops it
        // ahead of the driver's own atexit handlers. A manifest demanding the
        // software rasterizer keeps the selection installed above instead,
        // because the master is opened from `ACACIA_GPU_TEST_ADAPTER`. Keep a
        // device already owned by the offscreen app: replacing its stores here
        // invalidates the material pipelines and buffers created with that device.
        #[cfg(test)]
        if _app.world.get_resource::<acacia_gpu::GpuDevice>().is_none()
            && *_app.world.resource::<acacia_gpu::GraphicsConfig>()
                == acacia_gpu::test_helpers::gpu_test_graphics_config()
        {
            if let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() {
                GpuPlugin::insert_device(_app, gpu);
            }
        }
        GpuPlugin::try_build(_app).map_err(|err| {
            PlayError::backend(format!("failed to initialize play-mode graphics: {err}"))
        })?;
    }
    // The 3D counterpart of the `acacia-rendering2d` branch below: register the 3D
    // components and their `.node` descriptors so an authored Camera3D or
    // DirectionalLight3D survives canonicalization instead of being dropped.
    // `RenderPlugin3D` is data-only -- its PreRender systems early-return
    // without a GPU device, so the physics and scripting backends can install it.
    #[cfg(feature = "editor-package-acacia-rendering3d")]
    if packages.contains("acacia-rendering3d") {
        _app.add_plugin(acacia_render3d::RenderPlugin3D);
    }
    #[cfg(feature = "editor-package-acacia-compute")]
    if packages.contains("acacia-compute") {
        _app.add_plugin(GpuComputePlugin);
    }
    // Per-dimension registration: a project that selects only the 3D physics
    // package gets `PhysicsPlugin3D`, and a 2D-only selection gets only
    // `PhysicsPlugin2D` (added below). The plugins themselves guard against a
    // duplicate `build` when `build_physics_app` already added the base stack,
    // so a repeat add here is a no-op rather than a double physics step.
    #[cfg(feature = "editor-package-acacia-physics3d")]
    if packages.contains("acacia-physics3d") {
        _app.add_plugin(PhysicsPlugin3D);
    }
    #[cfg(all(
        feature = "editor-package-acacia-animation3d",
        not(feature = "editor-package-acacia-rendering3d")
    ))]
    if packages.contains("acacia-animation3d") {
        _app.add_plugin(acacia_animation3d::AnimationRuntimePlugin);
    }
    #[cfg(all(
        feature = "editor-package-acacia-animation3d",
        feature = "editor-package-acacia-rendering3d"
    ))]
    if packages.contains("acacia-animation3d") {
        if packages.contains("acacia-rendering3d") {
            _app.add_plugin(acacia_animation3d::AnimationPlugin3D);
        } else {
            _app.add_plugin(acacia_animation3d::AnimationRuntimePlugin);
        }
    }
    #[cfg(feature = "editor-package-acacia-audio")]
    if packages.contains("acacia-audio") {
        _app.add_plugin(acacia_audio::AudioPlugin::without_output());
    }
    #[cfg(feature = "editor-package-acacia-tweening")]
    if packages.contains("acacia-tweening") {
        _app.add_plugin(acacia_tween::TweenPlugin::default());
    }
    #[cfg(feature = "editor-package-acacia-ui")]
    if packages.contains("acacia-ui") {
        _app.add_plugin(acacia_ui::UiPlugin);
    }
    #[cfg(feature = "editor-package-acacia-rendering2d")]
    if packages.contains("acacia-rendering2d") {
        _app.add_plugin(acacia_render2d::SpritePlugin);
    }
    #[cfg(feature = "editor-package-acacia-animation2d")]
    if packages.contains("acacia-animation2d") {
        _app.add_plugin(acacia_animation2d::AnimationPlugin2D);
    }
    #[cfg(feature = "editor-package-acacia-physics2d")]
    if packages.contains("acacia-physics2d") {
        _app.add_plugin(acacia_physics2d_rapier::PhysicsPlugin2D);
    }
    #[cfg(feature = "editor-package-acacia-tilemap")]
    if packages.contains("acacia-tilemap") {
        _app.add_plugin(acacia_tilemap::TilemapPlugin);
    }

    Ok(())
}

/// Open the project's audio output the way the player's `boot_project` does,
/// after the authored settings load. A host without an output device still
/// enters Play: the audio runtime reports the device it could not open and
/// carries on with a clock that does not advance, exactly as the player does.
pub(super) fn start_audio_output(_app: &mut App, project_root: &Path) -> Result<(), PlayError> {
    let manifest = load_manifest(project_root, "play mode audio")?;
    let packages = manifest.resolve_engine_packages().map_err(|err| {
        PlayError::backend(format!(
            "failed to resolve engine packages for play mode audio: {err}"
        ))
    })?;
    let _ = &packages;
    #[cfg(feature = "editor-package-acacia-audio")]
    if packages.contains("acacia-audio") {
        _app.add_plugin(acacia_audio::AudioPlugin);
    }
    Ok(())
}

/// Resolve the source project's declared native C-ABI plugins for editor play.
///
/// Delegates to the same resolver `acacia build` uses
/// (`acacia_project::native_plugins`), so play mode agrees with the build on
/// both names a plugin crate carries: the Cargo `[package].name` we show the
/// user, and the `[lib].name` cargo actually names the compiled dylib after.
/// Entries come back sorted by manifest key for a deterministic load order
/// across play sessions.
///
/// Note the parity gap vs. `acacia build`: this loads whatever is already built
/// under `<crate>/target/debug` and never invokes cargo, so a plugin must be
/// built (or rebuilt) out-of-band before pressing Play. The native-play loader
/// turns a missing artifact into a fatal, actionable error.
pub(super) fn resolve_native_plugins(
    project_root: &Path,
) -> Result<Vec<ResolvedNativePlugin>, PlayError> {
    let manifest = load_manifest(project_root, "play mode native plugins")?;
    if manifest.native_plugins.is_empty() {
        return Ok(Vec::new());
    }
    acacia_project::native_plugins::resolve_native_plugins(project_root, &manifest, None, &|| false)
        .map_err(|err| {
            PlayError::backend(format!(
                "failed to resolve native plugins for play mode: {err}"
            ))
        })
}

/// The save data the built player of the project at `project_root` keeps, or
/// `None` when the project does not enable persistence.
#[cfg(feature = "editor-package-acacia-persistence")]
pub(super) fn player_persistence(
    project_root: &Path,
) -> Result<Option<acacia_runtime::PlayerPersistence>, PlayError> {
    let manifest = load_manifest(project_root, "play mode persistence")?;
    let packages = manifest.resolve_engine_packages().map_err(|err| {
        PlayError::backend(format!(
            "failed to resolve engine packages for play mode persistence: {err}"
        ))
    })?;
    if !packages.contains("acacia-persistence") {
        return Ok(None);
    }
    let persistence = load_persistence_settings(project_root).map_err(|err| {
        PlayError::backend(format!(
            "failed to load persistence settings for play mode: {err}"
        ))
    })?;
    let secret_key_env = persistence.secret_key_env_name().map(str::to_owned);
    Ok(Some(acacia_runtime::PlayerPersistence::new(
        manifest.project.name,
        persistence.max_save_slots,
        persistence.encryption,
        persistence.integrity,
        secret_key_env,
    )))
}

/// Install the built player's own save data, so Play and the player of the
/// same project read and write the same saves. A host that names its user
/// paths keeps them in its data directory instead.
pub(super) fn configure_play_persistence(
    app: &mut App,
    project_root: &Path,
    user_paths: Option<&AcaciaPaths>,
) -> Result<(), PlayError> {
    #[cfg(feature = "editor-package-acacia-persistence")]
    if let Some(persistence) = player_persistence(project_root)? {
        persistence
            .configure(app, user_paths.map(AcaciaPaths::data_dir))
            .map_err(|error| {
                PlayError::backend(format!(
                    "failed to configure play mode persistence: {error}"
                ))
            })?;
    }
    #[cfg(not(feature = "editor-package-acacia-persistence"))]
    let _ = (app, project_root, user_paths);
    Ok(())
}
