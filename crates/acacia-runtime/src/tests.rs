use super::*;

use crate::asset_data::data_dir_candidates;
#[cfg(not(target_arch = "wasm32"))]
use crate::coreclr_host::resolve_engine_bridge_dll;
#[cfg(not(target_arch = "wasm32"))]
use crate::managed_scripts::load_native_plugins;
use crate::pending_scripts::{
    attach_pending_managed_scripts, attach_pending_managed_scripts_report, script_type_id_from_name,
};
#[cfg(feature = "acacia-storage")]
use crate::persistence::persistence_protection_from_config;
#[cfg(not(target_arch = "wasm32"))]
use crate::world_boot::apply_project_renderer_merge;
#[cfg(all(feature = "acacia-render3d", feature = "acacia-ui"))]
use crate::world_boot::ensure_visible_world;

const TEST_LAYOUT_FINGERPRINT: u64 = 0x889b_f4eb_3dbf_c7f3;

fn runtime_config_with_packages(packages: &[&str]) -> RuntimeConfig {
    RuntimeConfig {
        engine_packages: packages
            .iter()
            .map(|package| (*package).to_string())
            .collect(),
        ..RuntimeConfig::default()
    }
}

fn runtime_2d_config() -> RuntimeConfig {
    runtime_config_with_packages(&[
        "acacia-core",
        "acacia-input",
        "acacia-render",
        "acacia-window",
        "acacia-render2d",
        "acacia-ui",
        "acacia-physics2d",
        "acacia-audio",
        "acacia-animation",
        "acacia-camera",
        "acacia-storage",
        "acacia-video",
    ])
}

fn runtime_3d_config() -> RuntimeConfig {
    RuntimeConfig::default_3d()
}

#[test]
fn window_output_requires_the_explicit_window_package() {
    assert!(!runtime_config_with_packages(&["acacia-core", "acacia-render"]).has_window_output());
    assert!(runtime_config_with_packages(&["acacia-core", "acacia-window"]).has_window_output());
}

#[test]
fn data_dir_candidates_cover_platform_layouts() {
    use std::path::{Path, PathBuf};

    // iOS: the bundle is flat — the executable and `data` both sit at the
    // `<App>.app` root, so assets are discovered beside the executable.
    let ios = data_dir_candidates(Some(Path::new("/var/containers/App.app/MyGame")), None);
    assert!(ios.contains(&PathBuf::from("/var/containers/App.app/data")));

    // macOS: `<App>.app/Contents/MacOS/<exe>` keeps assets in the sibling
    // Resources directory.
    let macos = data_dir_candidates(Some(Path::new("/Apps/Game.app/Contents/MacOS/Game")), None);
    assert!(macos.contains(&PathBuf::from("/Apps/Game.app/Contents/Resources/data")));

    // The working directory is always probed when provided.
    let cwd = data_dir_candidates(None, Some(Path::new("/work")));
    assert_eq!(cwd, vec![PathBuf::from("/work/data")]);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn shared_coreclr_engine_bridge_prefers_owner_engine_identity() {
    let root = std::env::temp_dir().join(format!(
        "acacia-runtime-engine-bridge-{}",
        std::process::id()
    ));
    let owner_dir = root.join("owner");
    let requested_dir = root.join("requested");
    std::fs::create_dir_all(&owner_dir).expect("create owner dir");
    std::fs::create_dir_all(&requested_dir).expect("create requested dir");
    let owner_engine = owner_dir.join("Acacia.Engine.dll");
    let requested_engine = requested_dir.join("Acacia.Engine.dll");
    std::fs::write(&owner_engine, b"owner").expect("write owner engine");
    std::fs::write(&requested_engine, b"requested").expect("write requested engine");

    assert_eq!(
        resolve_engine_bridge_dll(Some(&owner_engine), &requested_engine).unwrap(),
        owner_engine
    );
    assert_eq!(
        resolve_engine_bridge_dll(None, &requested_engine).unwrap(),
        requested_engine
    );

    std::fs::remove_dir_all(root).expect("clean temp dir");
}

#[cfg(all(feature = "acacia-render3d", feature = "acacia-ui"))]
#[test]
fn default_world_has_camera_and_renderable() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(acacia_node::NodePlugin);
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    app.add_plugin(acacia_render::RenderGraphPlugin);
    app.add_plugin(acacia_material::UnlitPlugin);
    app.add_plugin(acacia_ui::UiPlugin);
    ensure_visible_world(&mut app);

    assert!(app.world.all_entities().any(|entity| {
        app.world
            .get_component::<acacia_render::Camera3D>(entity)
            .is_some()
    }));
    assert!(app.world.all_entities().any(|entity| {
        app.world
            .get_component::<acacia_render::MeshRenderer>(entity)
            .is_some()
    }));
}

#[cfg(feature = "acacia-render2d")]
#[test]
fn isometric_angle_from_config_is_installed_before_sprite_plugin() {
    let config = RuntimeConfig {
        isometric_angle: Some(30.0),
        ..runtime_2d_config()
    };

    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(acacia_node::NodePlugin);
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    plugins::packages::apply_runtime_config(&mut app, &config);

    let proj = app
        .world
        .get_resource::<acacia_render2d::IsometricProjection>()
        .expect("IsometricProjection resource should be present");
    let expected_cos = 30_f32.to_radians().cos();
    let expected_sin = 30_f32.to_radians().sin();
    assert!(
        (proj.axis.x - expected_cos).abs() < 1e-6,
        "axis.x mismatch: {} vs {expected_cos}",
        proj.axis.x
    );
    assert!(
        (proj.axis.y - expected_sin).abs() < 1e-6,
        "axis.y mismatch: {} vs {expected_sin}",
        proj.axis.y
    );
}

#[cfg(feature = "acacia-render2d")]
#[test]
fn y_sort_scale_from_config_is_installed_before_sprite_plugin() {
    let config = RuntimeConfig {
        y_sort_scale: Some(100.0),
        ..runtime_2d_config()
    };

    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(acacia_node::NodePlugin);
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    plugins::packages::apply_runtime_config(&mut app, &config);

    let scale = app
        .world
        .get_resource::<acacia_render2d::YSortScale>()
        .expect("YSortScale resource should be present");
    assert_eq!(scale.0, 100.0);
}

#[cfg(feature = "acacia-render2d")]
#[test]
fn y_sort_scale_defaults_to_one_when_unconfigured() {
    let config = runtime_2d_config();

    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(acacia_node::NodePlugin);
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    plugins::packages::apply_runtime_config(&mut app, &config);

    let scale = app
        .world
        .get_resource::<acacia_render2d::YSortScale>()
        .expect("SpritePlugin should default the YSortScale resource");
    assert_eq!(scale.0, 1.0);
}

#[cfg(all(feature = "acacia-render2d", not(feature = "server")))]
#[test]
fn runtime_2d_group_registers_unified_render2d_feature() {
    let config = runtime_2d_config();

    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_resource(acacia_render::RenderPipeline::new());
    plugins::packages::apply_runtime_config(&mut app, &config);

    let pipeline = app.world.resource::<acacia_render::RenderPipeline>();
    let features: Vec<&'static str> = pipeline.feature_info().iter().map(|info| info.id).collect();
    let render2d_count = features
        .iter()
        .filter(|id| **id == "acacia::render2d")
        .count();

    assert_eq!(
        render2d_count, 1,
        "runtime 2D group must register one unified 2D feature; features: {features:?}"
    );
    assert!(
        !features.contains(&"acacia::tilemap"),
        "runtime 2D group should not register a separate tilemap render feature; features: {features:?}"
    );
}

#[cfg(all(
    feature = "acacia-render2d",
    feature = "acacia-ui",
    feature = "acacia-video",
    not(feature = "server")
))]
#[test]
fn runtime_2d_only_tail_targets_graph_output() {
    let config = runtime_2d_config();

    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    plugins::base::add_platform_plugins_before_render_core(&mut app, &config);
    app.add_plugin(acacia_render::RenderCorePlugin);
    plugins::render::add_2d_render_pipeline(&mut app);
    plugins::packages::apply_runtime_config(&mut app, &config);
    plugins::tail::add_2d_tail_plugins(&mut app, &config);

    let pipeline = app.world.resource::<acacia_render::RenderPipeline>();
    let ids: Vec<&'static str> = pipeline.feature_info().iter().map(|info| info.id).collect();
    assert!(
        ids.iter().any(|id| *id == "acacia::video_cutscene"),
        "2D-only runtime tail must install video cutscene pass, got {ids:?}"
    );
    assert!(
        ids.iter().any(|id| *id == "acacia::ui_overlay"),
        "2D-only runtime tail must install UI overlay pass, got {ids:?}"
    );
    pipeline
        .validate()
        .unwrap_or_else(|errors| panic!("2D-only runtime pipeline must validate: {errors:?}"));
}

#[test]
fn runtime_plugin_composition_is_split_from_plugins_root() {
    let plugins_root = include_str!("plugins.rs");
    let pipeline_src = include_str!("plugins/pipeline.rs");

    assert!(
        plugins_root.contains("mod pipeline;"),
        "runtime plugins root must register a focused pipeline module"
    );
    assert!(
        plugins_root.contains("pub(crate) use pipeline::add_platform_plugins_for_config;"),
        "runtime plugins root must re-export the pipeline entry point"
    );
    assert!(
        !plugins_root.contains("fn add_standard_platform_plugins("),
        "runtime plugins root must not own standard pipeline composition"
    );
    assert!(
        !plugins_root.contains("fn add_2d_only_platform_plugins("),
        "runtime plugins root must not own 2D-only pipeline composition"
    );
    assert!(
        pipeline_src.contains("fn add_standard_platform_plugins("),
        "pipeline module must own standard runtime plugin composition"
    );
    assert!(
        pipeline_src.contains("fn add_2d_only_platform_plugins("),
        "pipeline module must own 2D-only runtime plugin composition"
    );
}

#[test]
fn runtime_render_package_plugins_are_split_from_render_pipeline() {
    let render_src = include_str!("plugins/render.rs");
    let render_packages_src = include_str!("plugins/render/packages.rs");

    assert!(
        render_src.contains("#[path = \"render/packages.rs\"]\nmod packages;"),
        "runtime render entrypoint must load package render composition through a focused module"
    );
    assert!(
        render_src.contains("packages::add_platform_render_plugins_after_gpu(app, config);"),
        "runtime render entrypoint must delegate package render composition"
    );
    assert!(
        render_src.contains("add_2d_render_pipeline"),
        "runtime render entrypoint must still own the shared 2D render pipeline helper"
    );
    for marker in [
        "UnlitPlugin",
        "TerrainRenderPlugin",
        "AnimationPlugin",
        "VfxRenderPlugin",
    ] {
        assert!(
            !render_src.contains(marker),
            "runtime render entrypoint must not own package render plugin `{marker}`"
        );
        assert!(
            render_packages_src.contains(marker),
            "runtime render package module must own package render plugin `{marker}`"
        );
    }
}

#[test]
fn legacy_ffi_export_retention_is_split_from_runtime_entrypoint() {
    let ffi_exports_src = include_str!("ffi_exports.rs");
    let legacy_src = include_str!("ffi_exports/legacy.rs");

    assert!(
        ffi_exports_src.contains("#[path = \"ffi_exports/legacy.rs\"]\nmod legacy;"),
        "runtime FFI exports entrypoint must load legacy retainers through a focused module"
    );
    assert!(
        ffi_exports_src.contains("legacy::retain_legacy_ffi_exports();"),
        "runtime FFI exports entrypoint must delegate hand-retained exports"
    );
    assert!(
        ffi_exports_src.contains("retain_generated_ffi_exports();"),
        "runtime FFI exports entrypoint must still retain generated API-described exports"
    );
    for symbol in [
        "acacia_audio_play",
        "acacia_render2d_sprite_renderer2d_set_flip_x",
        "acacia_collision_matrix_2d_get",
        "acacia_particle_death_events_read",
        "acacia_terrain_create_tile",
        "acacia_net_listen",
    ] {
        assert!(
            !ffi_exports_src.contains(symbol),
            "runtime FFI exports entrypoint must not own legacy symbol `{symbol}`"
        );
        assert!(
            legacy_src.contains(symbol),
            "legacy FFI export module must own legacy symbol `{symbol}`"
        );
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn runtime_2d_only_applies_camera2d_project_renderer_merge() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    static APPLY_CALLS: AtomicUsize = AtomicUsize::new(0);
    static SOURCE_KIND: AtomicUsize = AtomicUsize::new(usize::MAX);

    unsafe extern "C" fn fake_enter(
        _buf_ptr: *const u8,
        _buf_len: i32,
        _out_buf_ptr: *mut *mut u8,
        _out_buf_len: *mut i32,
    ) -> i32 {
        0
    }
    unsafe extern "C" fn fake_apply(source_kind: i32) -> i32 {
        APPLY_CALLS.fetch_add(1, Ordering::SeqCst);
        SOURCE_KIND.store(source_kind as usize, Ordering::SeqCst);
        0
    }
    unsafe extern "C" fn fake_free(_ptr: *mut u8) {}

    APPLY_CALLS.store(0, Ordering::SeqCst);
    SOURCE_KIND.store(usize::MAX, Ordering::SeqCst);
    let config = runtime_2d_config();
    let mut world = acacia_ecs::World::new();
    world.insert_resource(acacia_scripting::dispatch::ManagedPlayDispatcher {
        enter: fake_enter,
        exit: None,
        free: fake_free,
        apply_project_renderer: Some(fake_apply),
    });

    apply_project_renderer_merge(&mut world, &config);

    assert_eq!(
        APPLY_CALLS.load(Ordering::SeqCst),
        1,
        "2D-only runtimes must merge the authored Camera2D renderer into the 2D pipeline"
    );
    assert_eq!(
        SOURCE_KIND.load(Ordering::SeqCst),
        1,
        "2D-only runtimes must request the Camera2D renderer"
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn runtime_3d_applies_project_renderer_merge() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    static APPLY_CALLS: AtomicUsize = AtomicUsize::new(0);
    static SOURCE_KIND: AtomicUsize = AtomicUsize::new(usize::MAX);

    unsafe extern "C" fn fake_enter(
        _buf_ptr: *const u8,
        _buf_len: i32,
        _out_buf_ptr: *mut *mut u8,
        _out_buf_len: *mut i32,
    ) -> i32 {
        0
    }
    unsafe extern "C" fn fake_apply(source_kind: i32) -> i32 {
        APPLY_CALLS.fetch_add(1, Ordering::SeqCst);
        SOURCE_KIND.store(source_kind as usize, Ordering::SeqCst);
        0
    }
    unsafe extern "C" fn fake_free(_ptr: *mut u8) {}

    APPLY_CALLS.store(0, Ordering::SeqCst);
    SOURCE_KIND.store(usize::MAX, Ordering::SeqCst);
    let config = runtime_3d_config();
    let mut world = acacia_ecs::World::new();
    world.insert_resource(acacia_scripting::dispatch::ManagedPlayDispatcher {
        enter: fake_enter,
        exit: None,
        free: fake_free,
        apply_project_renderer: Some(fake_apply),
    });

    apply_project_renderer_merge(&mut world, &config);

    assert_eq!(
        APPLY_CALLS.load(Ordering::SeqCst),
        1,
        "3D runtimes must still merge the authored renderer asset"
    );
    assert_eq!(
        SOURCE_KIND.load(Ordering::SeqCst),
        0,
        "3D runtimes must request the Camera3D renderer"
    );
}

#[cfg(all(feature = "acacia-video", not(feature = "server")))]
#[test]
fn platform_plugins_register_video_player_descriptor() {
    // The data-only plugin assembly every boot path runs before loading the
    // startup scene must register the `VideoPlayer` descriptor, or a built
    // game silently drops a `VideoPlayer` node at canonicalization and the
    // whole startup-scene load aborts with `UnknownComponent`.
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    let config = runtime_config_with_packages(&[
        "acacia-core",
        "acacia-input",
        "acacia-ui",
        "acacia-audio",
        "acacia-video",
    ]);
    plugins::base::add_platform_plugins_before_render_core(&mut app, &config);

    let registry = app
        .world
        .get_resource::<acacia_node::NodeComponentRegistry>()
        .expect("NodePlugin installs the component registry");
    assert!(
        registry.get_by_name("VideoPlayer").is_some(),
        "a shipped runtime must register the VideoPlayer descriptor so a \
             scene authored with one loads instead of failing"
    );

    // Compile-time guard that the runtime enables acacia-video's `ui`
    // feature, not just `world`. The `ui` module -- and these systems that
    // drive the `<Video>` element -- only exist when `ui` is compiled in,
    // so if the dep ever regresses to `default-features = false, features =
    // ["world"]`, this reference stops compiling and the regression is
    // caught here. (acacia-video's own tests cover that the systems
    // actually register on `App`; this only pins the feature on for the
    // shipped runtime.)
    let _ui_systems = (
        acacia_video::ui::ui_video_system,
        acacia_video::ui::video_ui_bind_system,
    );
}

#[cfg(all(
    feature = "acacia-render3d",
    feature = "acacia-ui",
    feature = "acacia-video"
))]
#[test]
fn platform_tail_splices_video_cutscene_under_ui_overlay() {
    // Mirror a render-capable boot: a `RenderPipeline` with tonemap/composite
    // (UnlitPlugin), the UI overlay (UiPlugin), then the cutscene splice.
    // The cutscene feature must land before `ui_overlay` so a CameraNearPlane
    // video draws over the scene but under the HUD.
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(acacia_render::RenderGraphPlugin);
    app.add_plugin(acacia_material::UnlitPlugin);
    app.add_plugin(acacia_ui::UiPlugin);
    app.add_plugin(acacia_video::VideoCutsceneRenderPlugin::ldr());

    let pipeline = app
        .world
        .get_resource::<acacia_render::RenderPipeline>()
        .expect("RenderGraphPlugin installs the pipeline");
    let ids: Vec<&'static str> = pipeline.feature_info().iter().map(|info| info.id).collect();
    let cutscene = ids.iter().position(|id| *id == "acacia::video_cutscene");
    let ui = ids.iter().position(|id| *id == "acacia::ui_overlay");
    assert!(
        cutscene.is_some(),
        "the runtime tail must splice the video cutscene feature, got {ids:?}"
    );
    assert!(
        cutscene < ui,
        "the cutscene must draw under the UI overlay, got {ids:?}"
    );
}

#[test]
fn attach_pending_managed_scripts_retains_failed_pending_fields_for_retry() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    static ENTER_CALLS: AtomicUsize = AtomicUsize::new(0);

    unsafe extern "C" fn fake_enter(
        _buf_ptr: *const u8,
        _buf_len: i32,
        _out_buf_ptr: *mut *mut u8,
        _out_buf_len: *mut i32,
    ) -> i32 {
        ENTER_CALLS.fetch_add(1, Ordering::SeqCst);
        0
    }
    unsafe extern "C" fn fake_free(_ptr: *mut u8) {}

    let mut world = acacia_ecs::World::new();
    world.insert_resource(acacia_scripting::dispatch::ManagedPlayDispatcher {
        enter: fake_enter,
        exit: None,
        free: fake_free,
        apply_project_renderer: None,
    });

    let entity = world.spawn();
    world.register_component::<acacia_scripting_core::PendingScriptFields>("PendingScriptFields");
    let mut pending = acacia_scripting_core::PendingScriptFields::default();
    pending
        .scripts
        .insert("Game.Scripts.Spawned".to_string(), Vec::new());
    world.add_component(entity, pending);

    attach_pending_managed_scripts(&mut world);
    assert_eq!(ENTER_CALLS.load(Ordering::SeqCst), 1);
    assert!(
        world
            .get_component::<acacia_scripting_core::PendingScriptFields>(entity)
            .is_some(),
        "failed pending script fields must remain retryable"
    );

    attach_pending_managed_scripts(&mut world);
    assert_eq!(ENTER_CALLS.load(Ordering::SeqCst), 2);
}

#[test]
fn pending_managed_script_attach_pass_installs_once_and_recurs() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    static ENTER_CALLS: AtomicUsize = AtomicUsize::new(0);

    unsafe extern "C" fn fake_enter(
        _buf_ptr: *const u8,
        _buf_len: i32,
        _out_buf_ptr: *mut *mut u8,
        _out_buf_len: *mut i32,
    ) -> i32 {
        ENTER_CALLS.fetch_add(1, Ordering::SeqCst);
        0
    }
    unsafe extern "C" fn fake_free(_ptr: *mut u8) {}

    ENTER_CALLS.store(0, Ordering::SeqCst);
    let mut app = App::new();
    app.world
        .insert_resource(acacia_scripting::dispatch::ManagedPlayDispatcher {
            enter: fake_enter,
            exit: None,
            free: fake_free,
            apply_project_renderer: None,
        });

    let entity = app.world.spawn();
    app.world
        .register_component::<acacia_scripting_core::PendingScriptFields>("PendingScriptFields");
    let mut pending = acacia_scripting_core::PendingScriptFields::default();
    pending
        .scripts
        .insert("Game.Scripts.Spawned".to_string(), Vec::new());
    app.world.add_component(entity, pending);

    install_pending_managed_script_attach_pass(&mut app);
    install_pending_managed_script_attach_pass(&mut app);

    app.run_once();
    assert_eq!(ENTER_CALLS.load(Ordering::SeqCst), 1);

    app.update();
    assert_eq!(ENTER_CALLS.load(Ordering::SeqCst), 2);
}

#[test]
fn attach_pending_managed_scripts_uses_canonical_name_for_historical_type() {
    use std::sync::Mutex;

    const CURRENT_NAME: &str = "Game.Current";
    const LEGACY_NAME: &str = "Game.Legacy";
    static REQUEST_NAMES: Mutex<Vec<String>> = Mutex::new(Vec::new());

    unsafe extern "C" fn fake_enter(
        buf_ptr: *const u8,
        buf_len: i32,
        out_buf_ptr: *mut *mut u8,
        out_buf_len: *mut i32,
    ) -> i32 {
        let request = unsafe { std::slice::from_raw_parts(buf_ptr, buf_len as usize) };
        let entity_bits = u64::from_le_bytes(request[0..8].try_into().unwrap());
        let name_len = u16::from_le_bytes(request[8..10].try_into().unwrap()) as usize;
        REQUEST_NAMES.lock().unwrap().push(
            std::str::from_utf8(&request[10..10 + name_len])
                .unwrap()
                .to_owned(),
        );

        let mut response = vec![0u8; 32];
        response[0..8].copy_from_slice(&entity_bits.to_le_bytes());
        response[8..16].copy_from_slice(&script_type_id_from_name(CURRENT_NAME).to_le_bytes());
        response[16..24].copy_from_slice(&1234u64.to_le_bytes());
        let ptr = response.as_mut_ptr();
        std::mem::forget(response);
        unsafe {
            *out_buf_ptr = ptr;
            *out_buf_len = 32;
        }
        1
    }
    unsafe extern "C" fn fake_free(ptr: *mut u8) {
        if !ptr.is_null() {
            unsafe {
                drop(Vec::from_raw_parts(ptr, 32, 32));
            }
        }
    }

    REQUEST_NAMES.lock().unwrap().clear();
    let mut world = acacia_ecs::World::new();
    world.insert_resource(acacia_scripting::dispatch::ManagedPlayDispatcher {
        enter: fake_enter,
        exit: None,
        free: fake_free,
        apply_project_renderer: None,
    });
    world.insert_resource(acacia_scripting::dispatch::ScriptDispatcher::new());
    world.insert_resource(acacia_scripting_core::ManagedScriptStore::new());

    let type_id = acacia_scripting_core::ScriptTypeId(script_type_id_from_name(CURRENT_NAME));
    let mut script_types = acacia_scripting_core::ScriptTypeMap::new();
    script_types.register(
        type_id,
        CURRENT_NAME.to_owned(),
        TEST_LAYOUT_FINGERPRINT,
        acacia_scripting_core::CallbackMask::NONE,
    );
    world.insert_resource(script_types);

    let mut field_map = acacia_scripting::field_map::FieldMapResource::from_entries(vec![
        acacia_scripting_core::field_map::seal_script_layout_fingerprint(
            acacia_scripting_core::field_map::FieldBlobEntry {
                type_id: type_id.0,
                layout_fingerprint: 0,
                type_aliases: vec![script_type_id_from_name(LEGACY_NAME)],
                blob_size: 0,
                blob_alignment: 1,
                fields: vec![],
                dynamic_fields: vec![],
                default_blob: vec![],
                dynamic_defaults: vec![],
            },
        )
        .expect("seal canonical v7 field-map fixture"),
    ]);
    field_map.register_name(CURRENT_NAME.to_owned(), type_id.0);
    world.insert_resource(field_map);

    let entity = world.spawn();
    acacia_scripting_core::PendingScriptFields::register(&mut world);
    let mut pending = acacia_scripting_core::PendingScriptFields::default();
    pending.insert_authored(LEGACY_NAME.to_owned(), b"Value = 7\n".to_vec());
    world.add_component(entity, pending);

    let report = attach_pending_managed_scripts_report(&mut world);

    assert_eq!(REQUEST_NAMES.lock().unwrap().as_slice(), [CURRENT_NAME]);
    assert_eq!(report.attempted_names, vec![CURRENT_NAME]);
    assert_eq!(report.attached, 1);
    assert_eq!(report.failed, 0);
    assert!(world
        .resource::<acacia_scripting_core::ManagedScriptStore>()
        .contains(entity, type_id));
    assert!(world
        .get_component::<acacia_scripting_core::PendingScriptFields>(entity)
        .is_none());
}

#[test]
fn attach_pending_managed_scripts_rejects_historical_name_collision() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    const CURRENT_NAME: &str = "Game.Current";
    const LEGACY_NAME: &str = "Game.Legacy";
    static ENTER_CALLS: AtomicUsize = AtomicUsize::new(0);

    unsafe extern "C" fn fake_enter(
        _buf_ptr: *const u8,
        _buf_len: i32,
        _out_buf_ptr: *mut *mut u8,
        _out_buf_len: *mut i32,
    ) -> i32 {
        ENTER_CALLS.fetch_add(1, Ordering::SeqCst);
        0
    }
    unsafe extern "C" fn fake_free(_ptr: *mut u8) {}

    ENTER_CALLS.store(0, Ordering::SeqCst);
    let mut world = acacia_ecs::World::new();
    world.insert_resource(acacia_scripting::dispatch::ManagedPlayDispatcher {
        enter: fake_enter,
        exit: None,
        free: fake_free,
        apply_project_renderer: None,
    });
    let current_id = script_type_id_from_name(CURRENT_NAME);
    let mut field_map = acacia_scripting::field_map::FieldMapResource::from_entries(vec![
        acacia_scripting_core::field_map::seal_script_layout_fingerprint(
            acacia_scripting_core::field_map::FieldBlobEntry {
                type_id: current_id,
                layout_fingerprint: 0,
                type_aliases: vec![script_type_id_from_name(LEGACY_NAME)],
                blob_size: 0,
                blob_alignment: 1,
                fields: vec![],
                dynamic_fields: vec![],
                default_blob: vec![],
                dynamic_defaults: vec![],
            },
        )
        .expect("seal canonical v7 field-map fixture"),
    ]);
    field_map.register_name(CURRENT_NAME.to_owned(), current_id);
    world.insert_resource(field_map);

    let entity = world.spawn();
    acacia_scripting_core::PendingScriptFields::register(&mut world);
    let mut pending = acacia_scripting_core::PendingScriptFields::default();
    pending.insert_authored(CURRENT_NAME.to_owned(), Vec::new());
    pending.insert_authored(LEGACY_NAME.to_owned(), Vec::new());
    world.add_component(entity, pending);

    let report = attach_pending_managed_scripts_report(&mut world);

    assert_eq!(ENTER_CALLS.load(Ordering::SeqCst), 0);
    assert_eq!(report.attempted, 2);
    assert_eq!(report.attached, 0);
    assert_eq!(report.failed, 2);
    assert_eq!(report.failed_details.len(), 2);
    assert!(report
        .failed_details
        .iter()
        .all(|detail| detail.contains(CURRENT_NAME) && detail.contains(LEGACY_NAME)));
    let retained = world
        .get_component::<acacia_scripting_core::PendingScriptFields>(entity)
        .expect("colliding pending scripts must remain retryable");
    assert_eq!(retained.scripts.len(), 2);
    assert!(retained.scripts.contains_key(CURRENT_NAME));
    assert!(retained.scripts.contains_key(LEGACY_NAME));
}

#[test]
fn clone_during_pending_window_round_trips_fields_to_attach_pass() {
    use std::sync::Mutex;

    // Records (entity_bits, field toml) requested from managed instantiation.
    static ENTER_REQUESTS: Mutex<Vec<(u64, Vec<u8>)>> = Mutex::new(Vec::new());

    unsafe extern "C" fn recording_enter(
        buf_ptr: *const u8,
        buf_len: i32,
        _out_buf_ptr: *mut *mut u8,
        _out_buf_len: *mut i32,
    ) -> i32 {
        // Decode the request buffer: repeated
        // entity_bits(8) | name_len(2) | name | toml_len(4) | toml.
        let buf = unsafe { std::slice::from_raw_parts(buf_ptr, buf_len as usize) };
        let mut off = 0usize;
        let mut out = ENTER_REQUESTS.lock().unwrap();
        while off + 10 <= buf.len() {
            let entity_bits = u64::from_le_bytes(buf[off..off + 8].try_into().unwrap());
            off += 8;
            let name_len = u16::from_le_bytes(buf[off..off + 2].try_into().unwrap()) as usize;
            off += 2 + name_len;
            let toml_len = u32::from_le_bytes(buf[off..off + 4].try_into().unwrap()) as usize;
            off += 4;
            let toml = buf[off..off + toml_len].to_vec();
            off += toml_len;
            out.push((entity_bits, toml));
        }
        // Return no shells: this test asserts on the instantiation request, not
        // on managed shell creation (which requires the real managed runtime).
        0
    }
    unsafe extern "C" fn noop_free(_ptr: *mut u8) {}

    ENTER_REQUESTS.lock().unwrap().clear();

    let mut world = acacia_ecs::World::new();
    world.insert_resource(acacia_scripting::dispatch::ManagedPlayDispatcher {
        enter: recording_enter,
        exit: None,
        free: noop_free,
        apply_project_renderer: None,
    });

    // Register WITH clone glue, then stage authored fields on the source.
    acacia_scripting_core::PendingScriptFields::register(&mut world);
    let source = world.spawn();
    let mut pending = acacia_scripting_core::PendingScriptFields::default();
    pending.scripts.insert(
        "Game.Scripts.Spawned".to_string(),
        b"speed = 7.5\n".to_vec(),
    );
    world.add_component(source, pending);

    // Clone during the pending window -- before the attach pass runs.
    let clone = world
        .clone_entity_recursive(source, None, None)
        .expect("clone succeeds");

    attach_pending_managed_scripts(&mut world);

    let requests = ENTER_REQUESTS.lock().unwrap().clone();
    let entity_bits = |e: acacia_core::Entity| (e.generation() as u64) << 32 | e.index() as u64;
    let src_bits = entity_bits(source);
    let clone_bits = entity_bits(clone);
    let src_reqs: Vec<_> = requests.iter().filter(|(b, _)| *b == src_bits).collect();
    let clone_reqs: Vec<_> = requests.iter().filter(|(b, _)| *b == clone_bits).collect();
    assert_eq!(src_reqs.len(), 1, "source instantiated exactly once");
    assert_eq!(clone_reqs.len(), 1, "clone instantiated exactly once");
    assert_eq!(
        src_reqs[0].1, clone_reqs[0].1,
        "clone's deep-copied fields round-trip to the attach pass identical to the source"
    );
    assert_eq!(src_reqs[0].1, b"speed = 7.5\n".to_vec());

    let source_pending = world
        .get_component::<acacia_scripting_core::PendingScriptFields>(source)
        .expect("failed source attach remains pending");
    let clone_pending = world
        .get_component::<acacia_scripting_core::PendingScriptFields>(clone)
        .expect("failed clone attach remains pending");
    assert_eq!(source_pending.scripts, clone_pending.scripts);
    assert!(!std::ptr::eq(source_pending, clone_pending));
}

#[test]
fn attach_pending_managed_scripts_hydrates_authored_field_blob_in_managed_storage() {
    use std::sync::atomic::{AtomicU64, Ordering};

    const SCRIPT_NAME: &str = "Game.Scripts.Spawned";
    const ASSET_ID: &str = "00000000-0000-0000-0000-000000000001";
    static FREED_RESPONSE_HANDLE: AtomicU64 = AtomicU64::new(u64::MAX);

    unsafe extern "C" fn fake_enter(
        buf_ptr: *const u8,
        _buf_len: i32,
        out_buf_ptr: *mut *mut u8,
        out_buf_len: *mut i32,
    ) -> i32 {
        let entity_bits = unsafe { *(buf_ptr as *const u64) };
        let type_id = script_type_id_from_name(SCRIPT_NAME);
        let mut response = vec![0u8; 32];
        response[0..8].copy_from_slice(&entity_bits.to_le_bytes());
        response[8..16].copy_from_slice(&type_id.to_le_bytes());
        response[16..24].copy_from_slice(&1234u64.to_le_bytes());
        let ptr = response.as_mut_ptr();
        std::mem::forget(response);
        unsafe {
            *out_buf_ptr = ptr;
            *out_buf_len = 32;
        }
        1
    }
    unsafe extern "C" fn fake_free(ptr: *mut u8) {
        if !ptr.is_null() {
            unsafe {
                let bytes = std::slice::from_raw_parts(ptr, 32);
                FREED_RESPONSE_HANDLE.store(
                    u64::from_le_bytes(bytes[16..24].try_into().unwrap()),
                    Ordering::SeqCst,
                );
                drop(Vec::from_raw_parts(ptr, 32, 32));
            }
        }
    }
    FREED_RESPONSE_HANDLE.store(u64::MAX, Ordering::SeqCst);
    let mut world = acacia_ecs::World::new();
    world.insert_resource(acacia_scripting::dispatch::ManagedPlayDispatcher {
        enter: fake_enter,
        exit: None,
        free: fake_free,
        apply_project_renderer: None,
    });
    world.insert_resource(acacia_scripting_core::ManagedScriptStore::new());

    let type_id = acacia_scripting_core::ScriptTypeId(script_type_id_from_name(SCRIPT_NAME));
    let mut script_types = acacia_scripting_core::ScriptTypeMap::new();
    script_types.register(
        type_id,
        SCRIPT_NAME.to_string(),
        TEST_LAYOUT_FINGERPRINT,
        acacia_scripting_core::CallbackMask::NONE,
    );
    script_types.register_field_blob(type_id, 16, 16, 16);
    world.insert_resource(script_types);

    let mut field_map = acacia_scripting::field_map::FieldMapResource::from_entries(vec![
        acacia_scripting_core::field_map::seal_script_layout_fingerprint(
            acacia_scripting_core::field_map::FieldBlobEntry {
                type_id: type_id.0,
                layout_fingerprint: 0,
                type_aliases: vec![],
                blob_size: 16,
                blob_alignment: 16,
                fields: vec![acacia_scripting::field_map::FieldEntry {
                    type_tag: acacia_scripting::field_map::FIELD_TAG_ASSET_REF,
                    ecs_offset: 0,
                    name: "MusicLoop".to_string(),
                    aliases: vec![],
                }],
                dynamic_fields: Vec::new(),
                default_blob: vec![0; 16],
                dynamic_defaults: Vec::new(),
            },
        )
        .expect("seal canonical v7 field-map fixture"),
    ]);
    field_map.register_name(SCRIPT_NAME.to_string(), type_id.0);
    world.insert_resource(field_map);

    world.insert_resource(acacia_scripting::dispatch::ScriptDispatcher::new());

    let entity = world.spawn();
    world.register_component::<acacia_scripting_core::PendingScriptFields>("PendingScriptFields");
    let mut pending = acacia_scripting_core::PendingScriptFields::default();
    pending.scripts.insert(
        SCRIPT_NAME.to_string(),
        format!("MusicLoop = \"{ASSET_ID}\"\n").into_bytes(),
    );
    world.add_component(entity, pending);

    let report = attach_pending_managed_scripts_report(&mut world);

    assert_eq!(report.attempted, 1);
    assert_eq!(report.attached, 1);
    assert_eq!(report.failed, 0);
    assert_eq!(
        FREED_RESPONSE_HANDLE.load(Ordering::SeqCst),
        0,
        "successfully adopted handles must be claimed before freeing the enter response"
    );
    assert!(
        world
            .get_component::<acacia_scripting_core::PendingScriptFields>(entity)
            .is_none(),
        "pending script fields must still be consumed after attach"
    );
    let expected = uuid::Uuid::parse_str(ASSET_ID).unwrap();
    let blob = world
        .resource::<acacia_scripting_core::ManagedScriptStore>()
        .get(entity, type_id)
        .expect("attach must materialize managed script storage")
        .fixed_fields();
    assert_eq!(
        blob,
        expected.as_bytes(),
        "authored fields must hydrate directly into managed script storage"
    );
}

#[test]
fn attach_pending_managed_scripts_reports_zero_created_as_failed() {
    unsafe extern "C" fn fake_enter(
        _buf_ptr: *const u8,
        _buf_len: i32,
        _out_buf_ptr: *mut *mut u8,
        _out_buf_len: *mut i32,
    ) -> i32 {
        0
    }
    unsafe extern "C" fn fake_free(_ptr: *mut u8) {}

    let mut world = acacia_ecs::World::new();
    world.insert_resource(acacia_scripting::dispatch::ManagedPlayDispatcher {
        enter: fake_enter,
        exit: None,
        free: fake_free,
        apply_project_renderer: None,
    });

    let entity = world.spawn();
    let entity_bits = (entity.generation() as u64) << 32 | entity.index() as u64;
    world.register_component::<acacia_scripting_core::PendingScriptFields>("PendingScriptFields");
    let mut pending = acacia_scripting_core::PendingScriptFields::default();
    pending
        .scripts
        .insert("Game.Scripts.Spawned".to_string(), Vec::new());
    world.add_component(entity, pending);

    let report = attach_pending_managed_scripts_report(&mut world);
    assert_eq!(report.attempted, 1);
    assert_eq!(report.attached, 0);
    assert_eq!(report.failed, 1);
    assert_eq!(report.attempted_names, vec!["Game.Scripts.Spawned"]);
    assert_eq!(
        report.failed_details,
        vec![format!(
            "Game.Scripts.Spawned on entity {entity_bits:#x}: managed play enter returned non-positive created count 0"
        )]
    );
    assert!(world
        .get_component::<acacia_scripting_core::PendingScriptFields>(entity)
        .is_some());
}

#[test]
fn attach_pending_managed_scripts_names_native_attach_failures() {
    use std::sync::atomic::{AtomicU64, Ordering};

    static FREED_RESPONSE_HANDLE: AtomicU64 = AtomicU64::new(u64::MAX);

    unsafe extern "C" fn fake_enter(
        buf_ptr: *const u8,
        _buf_len: i32,
        out_buf_ptr: *mut *mut u8,
        out_buf_len: *mut i32,
    ) -> i32 {
        let entity_bits = unsafe { *(buf_ptr as *const u64) };
        let type_id = script_type_id_from_name("Game.Scripts.Spawned");
        let mut response = vec![0u8; 32];
        response[0..8].copy_from_slice(&entity_bits.to_le_bytes());
        response[8..16].copy_from_slice(&type_id.to_le_bytes());
        response[16..24].copy_from_slice(&1234u64.to_le_bytes());
        response[24] = 0;
        let ptr = response.as_mut_ptr();
        std::mem::forget(response);
        unsafe {
            *out_buf_ptr = ptr;
            *out_buf_len = 32;
        }
        1
    }
    unsafe extern "C" fn fake_free(ptr: *mut u8) {
        if !ptr.is_null() {
            unsafe {
                let bytes = std::slice::from_raw_parts(ptr, 32);
                FREED_RESPONSE_HANDLE.store(
                    u64::from_le_bytes(bytes[16..24].try_into().unwrap()),
                    Ordering::SeqCst,
                );
                drop(Vec::from_raw_parts(ptr, 32, 32));
            }
        }
    }

    FREED_RESPONSE_HANDLE.store(u64::MAX, Ordering::SeqCst);
    let mut world = acacia_ecs::World::new();
    world.insert_resource(acacia_scripting::dispatch::ManagedPlayDispatcher {
        enter: fake_enter,
        exit: None,
        free: fake_free,
        apply_project_renderer: None,
    });
    world.insert_resource(acacia_scripting::dispatch::ScriptDispatcher::new());

    let entity = world.spawn();
    let entity_bits = (entity.generation() as u64) << 32 | entity.index() as u64;
    let type_id =
        acacia_scripting_core::ScriptTypeId(script_type_id_from_name("Game.Scripts.Spawned"));
    let mut script_types = acacia_scripting_core::ScriptTypeMap::new();
    script_types.register(
        type_id,
        "Game.Scripts.Spawned".to_string(),
        TEST_LAYOUT_FINGERPRINT,
        acacia_scripting_core::CallbackMask::NONE,
    );
    world.insert_resource(script_types);
    let mut store = acacia_scripting_core::ManagedScriptStore::new();
    store
        .insert(
            entity,
            type_id,
            acacia_scripting_core::ManagedScriptEntry::new(
                acacia_scripting_core::ScriptSlot::new(
                    acacia_scripting_core::GCHandle(999),
                    entity_bits,
                    acacia_scripting_core::CallbackMask::NONE,
                ),
                Vec::new(),
            ),
            0,
        )
        .unwrap();
    world.insert_resource(store);
    world.register_component::<acacia_scripting_core::PendingScriptFields>("PendingScriptFields");
    let mut pending = acacia_scripting_core::PendingScriptFields::default();
    pending
        .scripts
        .insert("Game.Scripts.Spawned".to_string(), Vec::new());
    world.add_component(entity, pending);

    let report = attach_pending_managed_scripts_report(&mut world);
    assert_eq!(report.attempted, 1);
    assert_eq!(report.attached, 0);
    assert_eq!(report.failed, 1);
    assert_eq!(
        FREED_RESPONSE_HANDLE.load(Ordering::SeqCst),
        1234,
        "rejected handles must remain unclaimed so managed response cleanup releases them"
    );
    assert_eq!(
        report.failed_details,
        vec![format!(
            "Game.Scripts.Spawned on entity {entity_bits:#x}: AlreadyExists: entity already has a script of this type"
        )]
    );
    assert!(world
        .get_component::<acacia_scripting_core::PendingScriptFields>(entity)
        .is_some());
}

#[test]
fn cloned_reference_table_binds_before_save_without_managed_awake() {
    use std::collections::BTreeMap;

    const REFERENCE_TYPE: u64 = 0xc10e_5a0e;
    const SCRIPT_NAME: &str = "Game.CloneSaveOwner";

    let script_type = script_type_id_from_name(SCRIPT_NAME);
    let mut field_map = acacia_scripting_core::field_map::FieldMapResource::from_metadata(
        acacia_scripting_core::field_map::seal_field_map_metadata_layout_fingerprints(
            acacia_scripting_core::field_map::FieldMapMetadata {
                script_types: vec![acacia_scripting_core::field_map::FieldBlobEntry {
                    type_id: script_type,
                    layout_fingerprint: 0,
                    type_aliases: Vec::new(),
                    blob_size: 8,
                    blob_alignment: 8,
                    fields: vec![acacia_scripting_core::field_map::FieldEntry {
                        type_tag: acacia_scripting_core::field_map::FIELD_TAG_REFERENCE_RID,
                        ecs_offset: 0,
                        name: "Root".to_owned(),
                        aliases: Vec::new(),
                    }],
                    dynamic_fields: Vec::new(),
                    default_blob: vec![0; 8],
                    dynamic_defaults: Vec::new(),
                }],
                reference_types: vec![acacia_scripting_core::field_map::ReferenceTypeEntry {
                    full_name: "Game.CloneSaveReference".to_owned(),
                    factory_eligible: true,
                    field_blob: acacia_scripting_core::field_map::FieldBlobEntry {
                        type_id: REFERENCE_TYPE,
                        layout_fingerprint: 0,
                        type_aliases: Vec::new(),
                        blob_size: 0,
                        blob_alignment: 1,
                        fields: Vec::new(),
                        dynamic_fields: Vec::new(),
                        default_blob: Vec::new(),
                        dynamic_defaults: Vec::new(),
                    },
                }],
                reference_contracts: vec![acacia_scripting_core::field_map::ReferenceContract {
                    declared_type: "Game.CloneSaveReference".to_owned(),
                    implementers: vec![acacia_scripting_core::field_map::ReferenceImplementer {
                        full_name: "Game.CloneSaveReference".to_owned(),
                        type_id: REFERENCE_TYPE,
                    }],
                }],
                reference_bindings: vec![acacia_scripting_core::field_map::ReferenceBinding {
                    owner_kind: acacia_scripting_core::field_map::SerializedTypeOwnerKind::Script,
                    owner_type_id: script_type,
                    field_name: "Root".to_owned(),
                    role: acacia_scripting_core::field_map::ReferenceFieldRole::Fixed,
                    contract_id: acacia_scripting_core::field_map::ReferenceContractId(0),
                }],
            },
        )
        .expect("seal clone/save reference metadata"),
    );
    field_map.register_name(SCRIPT_NAME.to_owned(), script_type);
    let mut refs = acacia_node::file::SerializedReferenceTable::new();
    refs.insert(
        1,
        acacia_node::file::SerializedReferenceEntry::new(
            REFERENCE_TYPE,
            Vec::new(),
            BTreeMap::new(),
        )
        .unwrap(),
    )
    .unwrap();
    let file = acacia_node::file::NodeFile {
        header: acacia_node::file::NodeHeader {
            id: uuid::Uuid::new_v4(),
            name: "clone-save-reference".to_owned(),
            format_version: 1,
            settings: acacia_node::file::NodeSettings::default(),
        },
        nodes: vec![acacia_node::file::NodeData {
            id: uuid::Uuid::new_v4(),
            name: "ReferenceOwner".to_owned(),
            order: 0,
            parent: None,
            dimension: Some("general".to_owned()),
            transform_3d: None,
            transform_2d: None,
            components: toml::Table::new(),
            scripts: toml::Table::from_iter([(
                SCRIPT_NAME.to_owned(),
                toml::Value::Table(toml::Table::from_iter([(
                    "Root".to_owned(),
                    toml::Value::Integer(1),
                )])),
            )]),
            refs,
            instance: None,
            overrides: None,
        }],
    };

    let mut app = acacia_app::App::new();
    app.add_plugin(acacia_scripting::ScriptingPlugin);
    app.world.insert_resource(field_map);
    let registry = acacia_node::NodeComponentRegistry::new();
    let loaded = acacia_node::load::load_node_file(&mut app.world, &registry, &file).unwrap();
    let source = loaded.root_entities[0];
    let cloned = app
        .world
        .clone_entity_recursive(source, None, None)
        .unwrap();
    app.world.assign_id(cloned);

    assert_eq!(
        app.world
            .get_component::<acacia_scripting_core::ScriptReferenceTable>(cloned)
            .unwrap()
            .entity(),
        Some(cloned)
    );
    let saved = acacia_node::save_node(
        &app.world,
        &registry,
        uuid::Uuid::new_v4(),
        "clone-save-reference",
        &[cloned],
    )
    .expect("clone must save before any managed Awake callback runs");
    assert_eq!(saved.nodes[0].refs.len(), 1);
}

const ATTACH_BATCH_SCRIPT_A: &str = "Game.AttachBatchA";
const ATTACH_BATCH_SCRIPT_B: &str = "Game.AttachBatchB";
const ATTACH_BATCH_REFERENCE_TYPE: u64 = 0xa77a_c001;

static ATTACH_BATCH_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
static ATTACH_BATCH_ENTER_CALLS: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);
static ATTACH_BATCH_RESPONSE_LEN: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);
static ATTACH_BATCH_RESPONSE_PTR: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);
static ATTACH_BATCH_DISPATCH_CALLS: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);
static ATTACH_BATCH_EARLY_STATUS: std::sync::atomic::AtomicU32 =
    std::sync::atomic::AtomicU32::new(u32::MAX);
static ATTACH_BATCH_EARLY_COUNT: std::sync::atomic::AtomicI32 =
    std::sync::atomic::AtomicI32::new(-1);
static ATTACH_BATCH_REJECT_COLLECTION: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
static ATTACH_BATCH_COLLECTED: std::sync::Mutex<Vec<u64>> = std::sync::Mutex::new(Vec::new());

unsafe extern "C" fn attach_batch_enter(
    buf_ptr: *const u8,
    buf_len: i32,
    out_buf_ptr: *mut *mut u8,
    out_buf_len: *mut i32,
) -> i32 {
    use std::sync::atomic::Ordering;

    ATTACH_BATCH_ENTER_CALLS.fetch_add(1, Ordering::SeqCst);
    let request = unsafe { std::slice::from_raw_parts(buf_ptr, buf_len as usize) };
    let mut offset = 0usize;
    let mut instances = Vec::new();
    while offset < request.len() {
        let entity_bits = u64::from_le_bytes(request[offset..offset + 8].try_into().unwrap());
        offset += 8;
        let name_len = u16::from_le_bytes(request[offset..offset + 2].try_into().unwrap()) as usize;
        offset += 2;
        let name = std::str::from_utf8(&request[offset..offset + name_len]).unwrap();
        offset += name_len;
        let fields_len =
            u32::from_le_bytes(request[offset..offset + 4].try_into().unwrap()) as usize;
        offset += 4 + fields_len;

        instances.extend_from_slice(&entity_bits.to_le_bytes());
        instances.extend_from_slice(&script_type_id_from_name(name).to_le_bytes());
        instances.extend_from_slice(&(0x5000_u64 + instances.len() as u64).to_le_bytes());
        instances.push(if name == ATTACH_BATCH_SCRIPT_A {
            acacia_scripting_core::CallbackMask::CB_AWAKE
        } else {
            0
        });
        instances.extend_from_slice(&[0; 7]);
    }
    let count = i32::try_from(instances.len() / 32).unwrap();
    ATTACH_BATCH_RESPONSE_LEN.store(instances.len(), Ordering::SeqCst);
    let ptr = instances.as_mut_ptr();
    let len = i32::try_from(instances.len()).unwrap();
    std::mem::forget(instances);
    ATTACH_BATCH_RESPONSE_PTR.store(ptr as usize, Ordering::SeqCst);
    unsafe {
        out_buf_ptr.write(ptr);
        out_buf_len.write(len);
    }
    count
}

unsafe extern "C" fn attach_batch_free(ptr: *mut u8) {
    use std::sync::atomic::Ordering;

    if ptr.is_null() {
        return;
    }
    let len = ATTACH_BATCH_RESPONSE_LEN.swap(0, Ordering::SeqCst);
    ATTACH_BATCH_RESPONSE_PTR.store(0, Ordering::SeqCst);
    unsafe {
        drop(Vec::from_raw_parts(ptr, len, len));
    }
}

unsafe extern "C" fn attach_batch_awake(_gc_handle: u64, entity_bits: u64) {
    use std::sync::atomic::Ordering;

    let collected = acacia_scripting::ffi::access::write_world(|world| {
        let entity = acacia_core::Entity::from(acacia_scripting_core::FfiEntity(entity_bits));
        let script_type =
            acacia_scripting_core::ScriptTypeId(script_type_id_from_name(ATTACH_BATCH_SCRIPT_A));
        world
            .resource_mut::<acacia_scripting_core::ManagedScriptStore>()
            .get_mut(entity, script_type)
            .unwrap()
            .fixed_fields_mut()
            .fill(0);
        acacia_scripting::ffi::script::collect_deferred_script_references_from_world(world, entity)
    })
    .unwrap();
    let (status, count) = match collected {
        Ok(count) => (
            acacia_scripting_core::StatusCode::Ok,
            i32::try_from(count).unwrap(),
        ),
        Err(_) => (acacia_scripting_core::StatusCode::InternalError, -1),
    };
    ATTACH_BATCH_EARLY_STATUS.store(status as u32, Ordering::SeqCst);
    ATTACH_BATCH_EARLY_COUNT.store(count, Ordering::SeqCst);
}

unsafe extern "C" fn attach_batch_dispatch_packet(packet_ptr: *mut u8, packet_len: u32) -> u32 {
    use std::sync::atomic::Ordering;

    ATTACH_BATCH_DISPATCH_CALLS.fetch_add(1, Ordering::SeqCst);
    let packet = unsafe { std::slice::from_raw_parts_mut(packet_ptr, packet_len as usize) };
    let (request, reject) = {
        use acacia_scripting_core::script_packet::{
            DispatchControlRecord, DispatchLifecycleEntry, Opcode, PacketView, RetirementIdentity,
            ScriptDispatchControl,
        };

        let view = PacketView::decode_request(packet).expect("valid attach-batch dispatch packet");
        let request = view.header();
        assert_eq!(request.opcode, Opcode::DispatchControl);
        let controls = view
            .records::<DispatchControlRecord>(
                request.records_offset,
                request.record_count,
                "attach-batch controls",
            )
            .expect("attach-batch controls");
        let mut saw_retirements = false;
        for control in controls {
            match control.control {
                ScriptDispatchControl::Awake => {
                    let entries = view
                        .records::<DispatchLifecycleEntry>(
                            control.entries_offset,
                            control.entry_count,
                            "attach-batch awake entries",
                        )
                        .expect("attach-batch awake entries");
                    for entry in entries {
                        unsafe { attach_batch_awake(entry.gc_handle, entry.entity_bits) };
                    }
                }
                ScriptDispatchControl::RetireReferences => {
                    saw_retirements = true;
                    let entries = view
                        .records::<RetirementIdentity>(
                            control.entries_offset,
                            control.entry_count,
                            "attach-batch retirement entries",
                        )
                        .expect("attach-batch retirement entries");
                    ATTACH_BATCH_COLLECTED
                        .lock()
                        .unwrap()
                        .extend(entries.iter().map(|entry| entry.reference_id));
                }
                _ => {}
            }
        }
        (
            request,
            saw_retirements && ATTACH_BATCH_REJECT_COLLECTION.load(Ordering::SeqCst),
        )
    };

    if reject {
        write_test_dispatch_response(
            packet,
            request,
            acacia_scripting_core::script_packet::PacketStatus::FatalManaged,
            true,
            "attach-batch retirement rejection",
        )
    } else {
        write_test_dispatch_response(
            packet,
            request,
            acacia_scripting_core::script_packet::PacketStatus::Ok,
            false,
            "",
        )
    }
}

fn write_test_dispatch_response(
    packet: &mut [u8],
    request: acacia_scripting_core::script_packet::PacketHeader,
    status: acacia_scripting_core::script_packet::PacketStatus,
    fatal: bool,
    detail: &str,
) -> u32 {
    use acacia_scripting_core::script_packet::{
        PacketHeader, PACKET_FLAG_FATAL, PACKET_FLAG_RESPONSE, PACKET_HEADER_BYTES,
    };

    packet.fill(0);
    let detail_bytes = detail.as_bytes();
    if !detail_bytes.is_empty() {
        packet[PACKET_HEADER_BYTES..PACKET_HEADER_BYTES + detail_bytes.len()]
            .copy_from_slice(detail_bytes);
    }
    let used_bytes = u32::try_from(PACKET_HEADER_BYTES + detail_bytes.len()).unwrap();
    PacketHeader {
        opcode: request.opcode,
        flags: PACKET_FLAG_RESPONSE | if fatal { PACKET_FLAG_FATAL } else { 0 },
        status,
        used_bytes,
        required_bytes: used_bytes,
        record_count: 0,
        records_offset: 0,
        payload_offset: if detail_bytes.is_empty() {
            0
        } else {
            PACKET_HEADER_BYTES as u32
        },
        payload_length: detail_bytes.len() as u32,
        request_id: request.request_id,
        transaction_id: 0,
        storage_epoch: request.storage_epoch,
    }
    .encode(packet)
    .unwrap();
    u32::from(status)
}

fn attach_batch_field_blob(type_id: u64) -> acacia_scripting_core::field_map::FieldBlobEntry {
    acacia_scripting_core::field_map::seal_script_layout_fingerprint(
        acacia_scripting_core::field_map::FieldBlobEntry {
            type_id,
            layout_fingerprint: 0,
            type_aliases: Vec::new(),
            blob_size: 8,
            blob_alignment: 8,
            fields: vec![acacia_scripting_core::field_map::FieldEntry {
                type_tag: acacia_scripting_core::field_map::FIELD_TAG_REFERENCE_RID,
                ecs_offset: 0,
                name: "Root".to_owned(),
                aliases: Vec::new(),
            }],
            dynamic_fields: Vec::new(),
            default_blob: vec![0; 8],
            dynamic_defaults: Vec::new(),
        },
    )
    .expect("seal canonical v7 field-map fixture")
}

fn setup_attach_batch_reference_world() -> (acacia_ecs::World, acacia_core::Entity) {
    use std::collections::BTreeMap;
    use std::sync::atomic::Ordering;

    ATTACH_BATCH_ENTER_CALLS.store(0, Ordering::SeqCst);
    ATTACH_BATCH_RESPONSE_LEN.store(0, Ordering::SeqCst);
    ATTACH_BATCH_RESPONSE_PTR.store(0, Ordering::SeqCst);
    ATTACH_BATCH_DISPATCH_CALLS.store(0, Ordering::SeqCst);
    ATTACH_BATCH_EARLY_STATUS.store(u32::MAX, Ordering::SeqCst);
    ATTACH_BATCH_EARLY_COUNT.store(-1, Ordering::SeqCst);
    ATTACH_BATCH_REJECT_COLLECTION.store(false, Ordering::SeqCst);
    ATTACH_BATCH_COLLECTED.lock().unwrap().clear();

    let script_a =
        acacia_scripting_core::ScriptTypeId(script_type_id_from_name(ATTACH_BATCH_SCRIPT_A));
    let script_b =
        acacia_scripting_core::ScriptTypeId(script_type_id_from_name(ATTACH_BATCH_SCRIPT_B));
    let mut world = acacia_ecs::World::new();
    world.insert_resource(acacia_scripting_core::dispatch::ManagedPlayDispatcher {
        enter: attach_batch_enter,
        exit: None,
        free: attach_batch_free,
        apply_project_renderer: None,
    });
    let mut dispatcher = acacia_scripting_core::dispatch::ScriptDispatcher::new();
    dispatcher.dispatch_packet = Some(attach_batch_dispatch_packet);
    world.insert_resource(dispatcher);
    world.insert_resource(acacia_scripting_core::script_packet::ScriptStorageEpoch::default());
    world.insert_resource(acacia_scripting_core::managed_dispatch::ManagedDispatchState::default());
    world.insert_resource(acacia_scripting_core::ManagedScriptStore::new());
    let script_a_blob = attach_batch_field_blob(script_a.0);
    let script_b_blob = attach_batch_field_blob(script_b.0);
    let mut script_types = acacia_scripting_core::ScriptTypeMap::new();
    script_types.register(
        script_a,
        ATTACH_BATCH_SCRIPT_A.to_owned(),
        script_a_blob.layout_fingerprint,
        acacia_scripting_core::CallbackMask(acacia_scripting_core::CallbackMask::CB_AWAKE),
    );
    script_types.register_field_blob(script_a, 8, 8, 8);
    script_types.register(
        script_b,
        ATTACH_BATCH_SCRIPT_B.to_owned(),
        script_b_blob.layout_fingerprint,
        acacia_scripting_core::CallbackMask::NONE,
    );
    script_types.register_field_blob(script_b, 8, 8, 8);
    world.insert_resource(script_types);

    let reference_blob = acacia_scripting_core::field_map::FieldBlobEntry {
        fields: vec![acacia_scripting_core::field_map::FieldEntry {
            type_tag: acacia_scripting_core::field_map::FIELD_TAG_REFERENCE_RID,
            ecs_offset: 0,
            name: "Next".to_owned(),
            aliases: Vec::new(),
        }],
        ..attach_batch_field_blob(ATTACH_BATCH_REFERENCE_TYPE)
    };
    let contract = acacia_scripting_core::field_map::ReferenceContract {
        declared_type: "Game.AttachBatchReference".to_owned(),
        implementers: vec![acacia_scripting_core::field_map::ReferenceImplementer {
            full_name: "Game.AttachBatchReference".to_owned(),
            type_id: ATTACH_BATCH_REFERENCE_TYPE,
        }],
    };
    let bindings = vec![
        acacia_scripting_core::field_map::ReferenceBinding {
            owner_kind: acacia_scripting_core::field_map::SerializedTypeOwnerKind::Script,
            owner_type_id: script_a.0,
            field_name: "Root".to_owned(),
            role: acacia_scripting_core::field_map::ReferenceFieldRole::Fixed,
            contract_id: acacia_scripting_core::field_map::ReferenceContractId(0),
        },
        acacia_scripting_core::field_map::ReferenceBinding {
            owner_kind: acacia_scripting_core::field_map::SerializedTypeOwnerKind::Script,
            owner_type_id: script_b.0,
            field_name: "Root".to_owned(),
            role: acacia_scripting_core::field_map::ReferenceFieldRole::Fixed,
            contract_id: acacia_scripting_core::field_map::ReferenceContractId(0),
        },
        acacia_scripting_core::field_map::ReferenceBinding {
            owner_kind: acacia_scripting_core::field_map::SerializedTypeOwnerKind::Reference,
            owner_type_id: ATTACH_BATCH_REFERENCE_TYPE,
            field_name: "Next".to_owned(),
            role: acacia_scripting_core::field_map::ReferenceFieldRole::Fixed,
            contract_id: acacia_scripting_core::field_map::ReferenceContractId(0),
        },
    ];
    let mut field_map = acacia_scripting_core::field_map::FieldMapResource::from_metadata(
        acacia_scripting_core::field_map::seal_field_map_metadata_layout_fingerprints(
            acacia_scripting_core::field_map::FieldMapMetadata {
                script_types: vec![script_a_blob, script_b_blob],
                reference_types: vec![acacia_scripting_core::field_map::ReferenceTypeEntry {
                    full_name: "Game.AttachBatchReference".to_owned(),
                    factory_eligible: true,
                    field_blob: reference_blob,
                }],
                reference_contracts: vec![contract],
                reference_bindings: bindings,
            },
        )
        .expect("seal attach-batch reference metadata"),
    );
    field_map.register_name(ATTACH_BATCH_SCRIPT_A.to_owned(), script_a.0);
    field_map.register_name(ATTACH_BATCH_SCRIPT_B.to_owned(), script_b.0);
    let schema = field_map.reference_schema();
    world.insert_resource(field_map);

    let entity = world.spawn();
    acacia_scripting_core::ScriptReferenceTable::register(&mut world);
    let mut table = acacia_scripting_core::ScriptReferenceTable::new(schema);
    table.bind_entity(entity).unwrap();
    let one = table.create(ATTACH_BATCH_REFERENCE_TYPE).unwrap();
    let two = table.create(ATTACH_BATCH_REFERENCE_TYPE).unwrap();
    let three = table.create(ATTACH_BATCH_REFERENCE_TYPE).unwrap();
    let four = table.create(ATTACH_BATCH_REFERENCE_TYPE).unwrap();
    let payload = |target: acacia_scripting_core::ReferenceId| {
        acacia_scripting_core::ReferencePayload::new(
            target.get().to_le_bytes().to_vec(),
            BTreeMap::new(),
        )
    };
    let mut transaction = table.transaction();
    transaction.replace_payload(one, payload(two)).unwrap();
    transaction.replace_payload(two, payload(one)).unwrap();
    transaction.replace_payload(three, payload(four)).unwrap();
    transaction.replace_payload(four, payload(three)).unwrap();
    transaction.commit().unwrap();
    for (reference, handle) in [(one, 0x101), (two, 0x102), (three, 0x103), (four, 0x104)] {
        table
            .try_install_gc_handle(reference, acacia_scripting_core::GCHandle(handle))
            .unwrap();
    }
    world.add_component(entity, table);

    acacia_scripting_core::PendingScriptFields::register(&mut world);
    let mut pending = acacia_scripting_core::PendingScriptFields::default();
    pending.insert_authored(ATTACH_BATCH_SCRIPT_A.to_owned(), b"Root = 1\n".to_vec());
    pending.insert_authored(ATTACH_BATCH_SCRIPT_B.to_owned(), b"Root = 1\n".to_vec());
    world.add_component(entity, pending);
    (world, entity)
}

#[test]
fn attach_batch_defers_awake_collection_until_all_script_roots_are_attached() {
    use std::sync::atomic::Ordering;

    let _serial = ATTACH_BATCH_TEST_LOCK.lock().unwrap();
    let (mut world, entity) = setup_attach_batch_reference_world();
    let report = attach_pending_managed_scripts_report(&mut world);

    assert_eq!(report.attempted, 2);
    assert_eq!(report.attached, 2);
    assert_eq!(report.failed, 0, "{:?}", report.failed_details);
    assert_eq!(
        ATTACH_BATCH_EARLY_STATUS.load(Ordering::SeqCst),
        acacia_scripting_core::StatusCode::Ok as u32
    );
    assert_eq!(ATTACH_BATCH_EARLY_COUNT.load(Ordering::SeqCst), 0);
    assert!(world
        .get_component::<acacia_scripting_core::PendingScriptFields>(entity)
        .is_none());

    let table = world
        .get_component::<acacia_scripting_core::ScriptReferenceTable>(entity)
        .unwrap();
    for id in [1, 2] {
        assert!(table
            .get(acacia_scripting_core::ReferenceId::new(id).unwrap())
            .is_some());
    }
    for id in [3, 4] {
        assert!(table
            .get(acacia_scripting_core::ReferenceId::new(id).unwrap())
            .is_none());
    }
    assert_eq!(ATTACH_BATCH_COLLECTED.lock().unwrap().as_slice(), [3, 4]);

    let script_b =
        acacia_scripting_core::ScriptTypeId(script_type_id_from_name(ATTACH_BATCH_SCRIPT_B));
    world
        .resource_mut::<acacia_scripting_core::ManagedScriptStore>()
        .get_mut(entity, script_b)
        .unwrap()
        .fixed_fields_mut()
        .fill(0);
    ATTACH_BATCH_COLLECTED.lock().unwrap().clear();
    let count = acacia_scripting::ffi::script::collect_deferred_script_references_from_world(
        &mut world, entity,
    )
    .unwrap();
    assert_eq!(count, 2);
    assert_eq!(ATTACH_BATCH_COLLECTED.lock().unwrap().as_slice(), [1, 2]);
}

#[test]
fn attach_batch_collection_callback_failure_is_not_retried() {
    use std::sync::atomic::Ordering;

    let _serial = ATTACH_BATCH_TEST_LOCK.lock().unwrap();
    let (mut world, entity) = setup_attach_batch_reference_world();
    ATTACH_BATCH_REJECT_COLLECTION.store(true, Ordering::SeqCst);
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        attach_pending_managed_scripts_report(&mut world)
    }));
    assert!(result.is_err());
    assert!(world
        .get_component::<acacia_scripting_core::PendingScriptFields>(entity)
        .is_none());
    let table = world
        .get_component::<acacia_scripting_core::ScriptReferenceTable>(entity)
        .unwrap();
    assert_eq!(table.len(), 2);
    assert!(table
        .get(acacia_scripting_core::ReferenceId::new(3).unwrap())
        .is_none());
    assert_eq!(ATTACH_BATCH_ENTER_CALLS.load(Ordering::SeqCst), 1);
    assert_eq!(ATTACH_BATCH_DISPATCH_CALLS.load(Ordering::SeqCst), 3);

    assert_eq!(
        ATTACH_BATCH_RESPONSE_PTR.load(Ordering::SeqCst),
        0,
        "the managed Enter response must be freed while unwinding"
    );

    let retry = attach_pending_managed_scripts_report(&mut world);
    assert_eq!(retry, Default::default());
    assert_eq!(ATTACH_BATCH_ENTER_CALLS.load(Ordering::SeqCst), 1);
    assert_eq!(ATTACH_BATCH_DISPATCH_CALLS.load(Ordering::SeqCst), 3);
}

#[cfg(feature = "acacia-storage")]
#[test]
fn persistence_protection_defaults_to_disabled() {
    let config = RuntimeConfig::default();
    let protection = persistence_protection_from_config(&config).unwrap();
    assert!(protection.is_none());
}

#[cfg(feature = "acacia-storage")]
#[test]
fn persistence_protection_requires_configured_secret() {
    let config = RuntimeConfig {
        persistence_encryption: "aes-256-gcm".to_string(),
        persistence_integrity: "hmac-sha256".to_string(),
        persistence_secret_key_env: Some("ACACIA_TEST_MISSING_SAVE_KEY".to_string()),
        ..RuntimeConfig::default()
    };

    let err = persistence_protection_from_config(&config).unwrap_err();
    assert!(err.to_string().contains("is not set"));
}

#[cfg(feature = "acacia-storage")]
#[test]
fn persistence_protection_accepts_env_secret() {
    std::env::set_var("ACACIA_TEST_PRESENT_SAVE_KEY", "test-secret");
    let config = RuntimeConfig {
        persistence_encryption: "aes_256_gcm".to_string(),
        persistence_integrity: "hmac_sha256".to_string(),
        persistence_secret_key_env: Some("ACACIA_TEST_PRESENT_SAVE_KEY".to_string()),
        ..RuntimeConfig::default()
    };

    let protection = persistence_protection_from_config(&config).unwrap();
    assert!(protection.is_some());
    std::env::remove_var("ACACIA_TEST_PRESENT_SAVE_KEY");
}

#[test]
fn native_plugins_table_parses_into_map() {
    let toml = "[native_plugins]\nfoo = \"plugins/libfoo.dylib\"\n";
    let config: RuntimeConfig = toml::from_str(toml).expect("config should parse");
    assert_eq!(
        config.native_plugins.get("foo").map(String::as_str),
        Some("plugins/libfoo.dylib")
    );
}

#[test]
fn runtime_config_rejects_startup_scene() {
    let toml = "startup_scene = \"worlds/main.bin\"\n";
    let result = toml::from_str::<RuntimeConfig>(toml);
    assert!(result.is_err());
}

#[test]
fn web_managed_dispatch_is_split_from_web_boot() {
    let web_src = include_str!("web.rs");
    let managed_src = include_str!("web/managed.rs");

    assert!(
        web_src.contains("mod managed;"),
        "web boot module must register a focused managed interop module"
    );
    for token in [
        "init_web_managed_scripts",
        "install_web_script_metadata",
        "validate_web_script_registrations",
        "web_managed_dispatch_packet",
        "__acaciaManagedDispatchPacket",
        "__acaciaManagedInit",
    ] {
        assert!(
            managed_src.contains(token),
            "web managed module must own `{token}`"
        );
    }
    assert!(
        !web_src.contains("fn web_managed_dispatch_packet"),
        "web boot module must not own browser managed callback adapters"
    );
    for removed in [
        "web_managed_on_awake",
        "web_managed_dispatch_batch",
        "web_dispatch_batch_passes",
        "__acaciaManagedOnAwake",
        "__acaciaManagedOnUpdate",
        "__acaciaManagedOnReferencesCollected",
        "web_managed_on_collision_3d",
        "web_managed_on_trigger_3d",
        "web_managed_on_collision_2d",
        "web_managed_on_trigger_2d",
        "__acaciaManagedOnCollision3D",
        "__acaciaManagedOnTrigger3D",
        "__acaciaManagedOnCollision2D",
        "__acaciaManagedOnTrigger2D",
    ] {
        assert!(!managed_src.contains(removed));
    }
}

#[test]
fn web_boot_data_and_fetch_are_split_from_web_entrypoint() {
    let web_src = include_str!("web.rs");
    let boot_data_src = include_str!("web/boot_data.rs");
    let fetch_src = include_str!("web/fetch.rs");

    for module in ["mod boot_data;", "mod fetch;"] {
        assert!(
            web_src.contains(module),
            "web entrypoint must register focused `{module}`"
        );
    }
    for token in [
        "load_web_boot_data",
        "catalog_groups",
        "project_setting_key",
        "behavior_manifest.json",
    ] {
        assert!(
            boot_data_src.contains(token),
            "web boot-data module must own `{token}`"
        );
        assert!(
            !web_src.contains(&format!("fn {token}")),
            "web entrypoint must not own `{token}`"
        );
    }
    for token in ["fetch_text", "fetch_optional_bytes", "fetch_response"] {
        assert!(
            fetch_src.contains(token),
            "web fetch module must own `{token}`"
        );
        assert!(
            !web_src.contains(&format!("fn {token}")),
            "web entrypoint must not own `{token}`"
        );
    }
}

#[test]
fn coreclr_managed_hosting_is_split_from_managed_scripts_root() {
    let managed_scripts_src = include_str!("managed_scripts.rs");
    let coreclr_src = include_str!("managed_scripts/coreclr.rs");

    assert!(
        managed_scripts_src.contains("mod coreclr;"),
        "managed scripts root must register the focused CoreCLR host module"
    );
    for token in [
        "load_coreclr_scripts",
        "ManagedCoreClrRuntimeResource",
        "first_coreclr_runtime_config",
        "shared_coreclr_host",
    ] {
        assert!(
            coreclr_src.contains(token),
            "coreclr module must own `{token}`"
        );
    }
    assert!(
        !managed_scripts_src.contains("fn load_coreclr_scripts"),
        "managed scripts root must not own CoreCLR hosting"
    );
}

#[test]
fn nativeaot_managed_hosting_is_split_from_managed_scripts_root() {
    let managed_scripts_src = include_str!("managed_scripts.rs");
    let nativeaot_src = include_str!("managed_scripts/nativeaot.rs");

    assert!(
        managed_scripts_src.contains("mod nativeaot;"),
        "managed scripts root must register the focused NativeAOT host module"
    );
    for token in [
        "load_native_scripts",
        "ManagedNativeRuntimeResource",
        "open_native_runtime",
        "first_native_script_library",
        "behavior_manifest.json",
    ] {
        assert!(
            nativeaot_src.contains(token),
            "nativeaot module must own `{token}`"
        );
    }
    assert!(
        !managed_scripts_src.contains("fn load_native_scripts"),
        "managed scripts root must not own NativeAOT hosting"
    );
}

#[cfg(not(target_arch = "wasm32"))]
const MANAGED_REFERENCE_PROBE_RELOAD: u8 = 1;
#[cfg(not(target_arch = "wasm32"))]
const MANAGED_REFERENCE_PROBE_TEARDOWN: u8 = 2;

#[cfg(not(target_arch = "wasm32"))]
static MANAGED_REFERENCE_COLLECTION_FORWARD: std::sync::Mutex<
    Option<acacia_scripting_core::dispatch::ManagedScriptDispatchPacketFn>,
> = std::sync::Mutex::new(None);
#[cfg(not(target_arch = "wasm32"))]
static MANAGED_REFERENCE_COLLECTION_MODE: std::sync::atomic::AtomicU8 =
    std::sync::atomic::AtomicU8::new(0);
#[cfg(not(target_arch = "wasm32"))]
static MANAGED_REFERENCE_COLLECTION_CALLS: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);
#[cfg(not(target_arch = "wasm32"))]
static MANAGED_REFERENCE_COLLECTION_ENTRIES: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);
#[cfg(not(target_arch = "wasm32"))]
static MANAGED_REFERENCE_COLLECTION_INVARIANT: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(true);

#[cfg(not(target_arch = "wasm32"))]
unsafe extern "C" fn observe_managed_reference_collection(
    packet_ptr: *mut u8,
    packet_len: u32,
) -> u32 {
    use acacia_scripting_core::script_packet::{
        DispatchControlRecord, Opcode, PacketView, RetirementIdentity, ScriptDispatchControl,
    };

    let packet = unsafe { std::slice::from_raw_parts_mut(packet_ptr, packet_len as usize) };
    let observed = (|| {
        let view = PacketView::decode_request(packet).map_err(|error| error.to_string())?;
        let header = view.header();
        if header.opcode != Opcode::DispatchControl {
            return Ok(());
        }
        let controls = view
            .records::<DispatchControlRecord>(
                header.records_offset,
                header.record_count,
                "managed reference probe controls",
            )
            .map_err(|error| error.to_string())?;
        for control in controls {
            if control.control != ScriptDispatchControl::RetireReferences {
                continue;
            }
            let entries = view
                .records::<RetirementIdentity>(
                    control.entries_offset,
                    control.entry_count,
                    "managed reference probe retirements",
                )
                .map_err(|error| error.to_string())?;
            observe_managed_reference_retirements(control.context_entity_bits, &entries);
        }
        Ok::<(), String>(())
    })();
    if observed.is_err() {
        MANAGED_REFERENCE_COLLECTION_INVARIANT.store(false, std::sync::atomic::Ordering::SeqCst);
    }

    let forward = *MANAGED_REFERENCE_COLLECTION_FORWARD
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let forward = forward.expect("managed dispatch callback must be installed");
    unsafe { forward(packet_ptr, packet_len) }
}

#[cfg(not(target_arch = "wasm32"))]
fn observe_managed_reference_retirements(
    entity_bits: u64,
    entries: &[acacia_scripting_core::script_packet::RetirementIdentity],
) {
    use std::sync::atomic::Ordering;

    let entity = acacia_scripting_core::FfiEntity(entity_bits);
    MANAGED_REFERENCE_COLLECTION_CALLS.fetch_add(1, Ordering::SeqCst);
    MANAGED_REFERENCE_COLLECTION_ENTRIES.fetch_add(entries.len(), Ordering::SeqCst);

    let mode = MANAGED_REFERENCE_COLLECTION_MODE.load(Ordering::SeqCst);
    let valid = acacia_scripting::ffi::access::read_world(|world| {
        let entity = acacia_core::Entity::from(entity);
        match mode {
            MANAGED_REFERENCE_PROBE_RELOAD => {
                let Some(table) =
                    world.get_component::<acacia_scripting_core::ScriptReferenceTable>(entity)
                else {
                    return false;
                };
                entries.iter().all(|retired| {
                    let expected_target: u64 = match retired.reference_id {
                        1 => 2,
                        2 => 1,
                        _ => return false,
                    };
                    let Ok(reference_id) =
                        acacia_scripting_core::ReferenceId::new(retired.reference_id)
                    else {
                        return false;
                    };
                    let Some(entry) = table.get(reference_id) else {
                        return false;
                    };
                    table.owner().get() == retired.table_owner_id
                        && entry.concrete_type_id() == retired.concrete_type_id
                        && entry.layout_id().get() == retired.layout_id
                        && entry.gc_handle().0 == 0
                        && entry.links().len() == 2
                        && entry
                            .links()
                            .iter()
                            .all(|link| link.target().get() == expected_target)
                })
            }
            MANAGED_REFERENCE_PROBE_TEARDOWN => world
                .get_component::<acacia_scripting_core::ScriptReferenceTable>(entity)
                .is_none(),
            _ => true,
        }
    })
    .unwrap_or(false);
    if !valid {
        MANAGED_REFERENCE_COLLECTION_INVARIANT.store(false, Ordering::SeqCst);
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn install_managed_reference_collection_probe(world: &mut acacia_ecs::World, mode: u8) {
    use std::sync::atomic::Ordering;

    let callback = world
        .resource::<acacia_scripting_core::dispatch::ScriptDispatcher>()
        .dispatch_packet
        .expect("managed dispatch callback must be installed");
    *MANAGED_REFERENCE_COLLECTION_FORWARD
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(callback);
    MANAGED_REFERENCE_COLLECTION_MODE.store(mode, Ordering::SeqCst);
    MANAGED_REFERENCE_COLLECTION_CALLS.store(0, Ordering::SeqCst);
    MANAGED_REFERENCE_COLLECTION_ENTRIES.store(0, Ordering::SeqCst);
    MANAGED_REFERENCE_COLLECTION_INVARIANT.store(true, Ordering::SeqCst);
    world
        .resource_mut::<acacia_scripting_core::dispatch::ScriptDispatcher>()
        .dispatch_packet = Some(observe_managed_reference_collection);
}

#[cfg(not(target_arch = "wasm32"))]
fn find_generated_source(root: &std::path::Path, file_name: &str) -> Option<std::path::PathBuf> {
    for entry in std::fs::read_dir(root).ok()? {
        let entry = entry.ok()?;
        let path = entry.path();
        if entry.file_type().ok()?.is_dir() {
            if let Some(found) = find_generated_source(&path, file_name) {
                return Some(found);
            }
        } else if path.file_name().and_then(|name| name.to_str()) == Some(file_name) {
            return Some(path);
        }
    }
    None
}

#[cfg(not(target_arch = "wasm32"))]
static MANAGED_REFERENCE_SCRIPTS: std::sync::OnceLock<tempfile::TempDir> =
    std::sync::OnceLock::new();

#[cfg(not(target_arch = "wasm32"))]
fn build_managed_reference_scripts() -> &'static tempfile::TempDir {
    MANAGED_REFERENCE_SCRIPTS.get_or_init(|| {
        let fixture_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../acacia-scripting/tests/fixtures/ScriptTestAssembly");
        let assembly_list = fixture_dir.join("obj/acacia-runtime-test-metadata-assemblies.txt");
        let _ = std::fs::remove_file(&assembly_list);
        let build = std::process::Command::new("dotnet")
            .arg("build")
            .arg("-c")
            .arg("Release")
            .arg("-p:AcaciaEditor=true")
            .arg(format!(
                "-p:AcaciaMetadataAssemblyList={}",
                assembly_list.display()
            ))
            .current_dir(&fixture_dir)
            .output()
            .expect("build ScriptTestAssembly fixture");
        assert!(
            build.status.success(),
            "ScriptTestAssembly build failed:\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&build.stdout),
            String::from_utf8_lossy(&build.stderr)
        );
        let mut metadata_assemblies = std::fs::read_to_string(&assembly_list)
            .expect("entry build must emit its metadata assembly list")
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(std::path::PathBuf::from)
            .collect::<Vec<_>>();
        metadata_assemblies.sort();
        metadata_assemblies.dedup();
        let mut metadata_names = metadata_assemblies
            .iter()
            .map(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .expect("metadata assembly filename")
                    .to_owned()
            })
            .collect::<Vec<_>>();
        metadata_names.sort();
        assert_eq!(
            metadata_names,
            ["ScriptPackageAssembly.dll", "ScriptTestAssembly.dll"]
        );
        let bootstrap_path = find_generated_source(
            &fixture_dir.join("obj/generated"),
            "GeneratedRuntimeBootstrap.g.cs",
        )
        .expect("entry build must emit GeneratedRuntimeBootstrap source");
        let bootstrap = std::fs::read_to_string(bootstrap_path)
            .expect("read generated entry runtime bootstrap");
        assert!(bootstrap.contains("global::Acacia.Generated.Modules.ScriptPackageAssembly_"));
        assert!(bootstrap.contains(".AcaciaGeneratedModule.RegisterScriptsForNativeHost();"));

        let scripts_dir = tempfile::tempdir().expect("create isolated managed scripts directory");
        let fixture_bin = fixture_dir.join("bin/Release/net10.0");
        for entry in std::fs::read_dir(&fixture_bin).expect("read ScriptTestAssembly output") {
            let entry = entry.expect("read ScriptTestAssembly output entry");
            if entry
                .file_type()
                .expect("read fixture output type")
                .is_file()
            {
                std::fs::copy(entry.path(), scripts_dir.path().join(entry.file_name()))
                    .expect("copy ScriptTestAssembly output");
            }
        }

        let weaver = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../dotnet/Acacia/Weaver/Acacia.Weaver.csproj");
        let mut metadata_command = std::process::Command::new("dotnet");
        metadata_command
            .arg("run")
            .arg("-c")
            .arg("Release")
            .arg("--project")
            .arg(weaver)
            .arg("--")
            .arg("--metadata");
        for assembly in &metadata_assemblies {
            metadata_command.arg("--assembly").arg(
                scripts_dir
                    .path()
                    .join(assembly.file_name().expect("metadata assembly filename")),
            );
        }
        let metadata = metadata_command
            .arg("--rust-output-dir")
            .arg(scripts_dir.path().join("rust"))
            .arg("--binary-output-dir")
            .arg(scripts_dir.path())
            .output()
            .expect("extract metadata from the exact woven ScriptTestAssembly fixture");
        assert!(
            metadata.status.success(),
            "ScriptTestAssembly metadata extraction failed:\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&metadata.stdout),
            String::from_utf8_lossy(&metadata.stderr)
        );
        assert!(scripts_dir.path().join("rust/script_fields.rs").is_file());
        assert!(scripts_dir.path().join("field_map.bin").is_file());
        assert!(scripts_dir.path().join("behavior_manifest.json").is_file());
        assert!(scripts_dir.path().join("data_manifest.json").is_file());
        assert!(scripts_dir
            .path()
            .join("descriptor_manifest.json")
            .is_file());
        scripts_dir
    })
}

#[cfg(not(target_arch = "wasm32"))]
static MANAGED_PLAY_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn managed_reference_fixture_emits_complete_weaver_metadata() {
    let _managed_play_guard = MANAGED_PLAY_TEST_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let scripts_dir = build_managed_reference_scripts();
    let field_map = acacia_scripting_core::field_map::load_named_field_map(scripts_dir.path())
        .expect("load paired Weaver metadata from the exact copied woven fixture");
    assert!(field_map
        .get_by_name("ScriptTestAssembly.ReferenceLifecycleScript")
        .is_some());
    assert!(field_map
        .reference_type_by_name("ScriptTestAssembly.LifecycleReference")
        .is_some());
    assert!(field_map
        .get_by_name("ScriptPackageAssembly.ReferencedPackageScript")
        .is_some());
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn entry_bootstrap_registers_referenced_package_script_in_one_metadata_set() {
    const PACKAGE_SCRIPT: &str = "ScriptPackageAssembly.ReferencedPackageScript";

    let _managed_play_guard = MANAGED_PLAY_TEST_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    crate::retain_managed_pinvoke_exports();
    let scripts_dir = build_managed_reference_scripts();
    let field_map = acacia_scripting_core::field_map::load_named_field_map(scripts_dir.path())
        .expect("load aggregated entry and package metadata");
    let expected = field_map
        .get_by_name(PACKAGE_SCRIPT)
        .expect("package script in aggregated metadata");
    let expected_type_id = expected.type_id;
    let expected_layout_fingerprint = expected.layout_fingerprint;

    let mut app = acacia_app::App::new();
    app.add_plugin(acacia_scripting::ScriptingPlugin);
    app.world.insert_resource(field_map);
    assert!(crate::setup_managed_play(&mut app, scripts_dir.path())
        .expect("run the single entry managed bootstrap"));

    let registration = app
        .world
        .resource::<acacia_scripting_core::script_type_map::ScriptTypeMap>()
        .get(acacia_scripting_core::script_host::ScriptTypeId(
            expected_type_id,
        ))
        .expect("entry bootstrap must register the referenced package script");
    assert_eq!(registration.name, PACKAGE_SCRIPT);
    assert_eq!(registration.layout_fingerprint, expected_layout_fingerprint);
    let installed = app
        .world
        .resource::<acacia_scripting_core::field_map::FieldMapResource>()
        .get_by_name(PACKAGE_SCRIPT)
        .expect("installed paired metadata must retain the package script");
    assert_eq!(installed.layout_fingerprint, expected_layout_fingerprint);

    crate::teardown_managed_play(&mut app.world).expect("shutdown managed play runtime");
}

#[cfg(not(target_arch = "wasm32"))]
fn managed_reference_node_file(
    field_map: &acacia_scripting_core::field_map::FieldMapResource,
) -> acacia_node::file::NodeFile {
    use std::collections::BTreeMap;

    const SCRIPT_NAME: &str = "ScriptTestAssembly.ReferenceLifecycleScript";
    const REFERENCE_NAME: &str = "ScriptTestAssembly.LifecycleReference";

    let reference = field_map
        .reference_type_by_name(REFERENCE_NAME)
        .expect("LifecycleReference metadata");
    let layout = &reference.field_blob;
    let make_reference = |value: i64, next: i64, shared: i64| {
        let mut fixed = layout.default_blob.clone();
        let mut authored = toml::Table::new();
        authored.insert("Value".to_string(), toml::Value::Integer(value));
        authored.insert("Next".to_string(), toml::Value::Integer(next));
        authored.insert("Shared".to_string(), toml::Value::Integer(shared));
        acacia_scripting_core::field_map::try_apply_toml_to_blob(
            &authored,
            &layout.fields,
            &mut fixed,
        )
        .expect("encode LifecycleReference payload");
        let dynamic = layout
            .dynamic_defaults
            .iter()
            .map(|field| (field.name.clone(), field.bytes.clone()))
            .collect::<BTreeMap<_, _>>();
        acacia_node::file::SerializedReferenceEntry::new(layout.type_id, fixed, dynamic)
            .expect("valid LifecycleReference payload")
    };

    let mut refs = acacia_node::file::SerializedReferenceTable::new();
    refs.insert(1, make_reference(11, 2, 2))
        .expect("insert root lifecycle reference");
    refs.insert(2, make_reference(22, 1, 1))
        .expect("insert shared lifecycle reference");

    let mut script_fields = toml::Table::new();
    script_fields.insert("Root".to_string(), toml::Value::Integer(1));
    let mut scripts = toml::Table::new();
    scripts.insert(SCRIPT_NAME.to_string(), toml::Value::Table(script_fields));

    acacia_node::file::NodeFile {
        header: acacia_node::file::NodeHeader {
            id: uuid::Uuid::new_v4(),
            name: "managed-reference-lifecycle".to_string(),
            format_version: 1,
            settings: acacia_node::file::NodeSettings::default(),
        },
        nodes: vec![acacia_node::file::NodeData {
            id: uuid::Uuid::new_v4(),
            name: "ReferenceLifecycle".to_string(),
            order: 0,
            parent: None,
            dimension: Some("general".to_string()),
            transform_3d: None,
            transform_2d: None,
            components: toml::Table::new(),
            scripts,
            refs,
            instance: None,
            overrides: None,
        }],
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Debug, Eq, PartialEq)]
struct ManagedReferenceTableSnapshot {
    owner: u64,
    entries: Vec<(
        u64,
        u64,
        u64,
        Vec<u8>,
        std::collections::BTreeMap<String, Vec<u8>>,
        Vec<u64>,
    )>,
}

#[cfg(not(target_arch = "wasm32"))]
fn managed_reference_table_snapshot(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
) -> ManagedReferenceTableSnapshot {
    let table = world
        .get_component::<acacia_scripting_core::ScriptReferenceTable>(entity)
        .expect("entity must carry a script reference table");
    let entries = table
        .iter()
        .map(|(id, entry)| {
            (
                id.get(),
                entry.concrete_type_id(),
                entry.layout_id().get(),
                entry.fixed().to_vec(),
                entry.dynamic().clone(),
                entry
                    .links()
                    .iter()
                    .map(|link| link.target().get())
                    .collect(),
            )
        })
        .collect();
    ManagedReferenceTableSnapshot {
        owner: table.owner().get(),
        entries,
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn managed_reference_handles(world: &acacia_ecs::World, entity: acacia_core::Entity) -> Vec<u64> {
    world
        .get_component::<acacia_scripting_core::ScriptReferenceTable>(entity)
        .expect("entity must carry a script reference table")
        .iter()
        .map(|(_, entry)| entry.gc_handle().0)
        .collect()
}

#[cfg(not(target_arch = "wasm32"))]
fn managed_reference_value(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
    reference_id: u64,
    layout: &acacia_scripting_core::field_map::FieldBlobEntry,
) -> i32 {
    let field = layout
        .fields
        .iter()
        .find(|field| field.name == "Value")
        .expect("LifecycleReference.Value metadata");
    let offset = usize::from(field.ecs_offset);
    let id = acacia_scripting_core::ReferenceId::new(reference_id).expect("valid reference ID");
    let fixed = world
        .get_component::<acacia_scripting_core::ScriptReferenceTable>(entity)
        .expect("entity must carry a script reference table")
        .get(id)
        .expect("reference entry must exist")
        .fixed();
    i32::from_le_bytes(fixed[offset..offset + 4].try_into().unwrap())
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct ManagedReferenceScriptState {
    root: u64,
    observation: i32,
    awake_count: i32,
    generation: u64,
    gc_handle: u64,
}

#[cfg(not(target_arch = "wasm32"))]
fn managed_reference_script_state(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
    layout: &acacia_scripting_core::field_map::FieldBlobEntry,
) -> ManagedReferenceScriptState {
    let type_id = acacia_scripting_core::ScriptTypeId(layout.type_id);
    let entry = world
        .resource::<acacia_scripting_core::ManagedScriptStore>()
        .get(entity, type_id)
        .expect("ReferenceLifecycleScript managed storage");
    let fixed = entry.fixed_fields();
    assert_eq!(fixed.len(), usize::try_from(layout.blob_size).unwrap());

    let offset = |name: &str| {
        usize::from(
            layout
                .fields
                .iter()
                .find(|field| field.name == name)
                .unwrap_or_else(|| panic!("missing {name} field metadata"))
                .ecs_offset,
        )
    };
    let root = offset("Root");
    let observation = offset("Observation");
    let awake_count = offset("AwakeCount");
    let generation = offset("ReferenceGeneration");
    ManagedReferenceScriptState {
        root: u64::from_le_bytes(fixed[root..root + 8].try_into().unwrap()),
        observation: i32::from_le_bytes(fixed[observation..observation + 4].try_into().unwrap()),
        awake_count: i32::from_le_bytes(fixed[awake_count..awake_count + 4].try_into().unwrap()),
        generation: u64::from_le_bytes(fixed[generation..generation + 8].try_into().unwrap()),
        gc_handle: entry.slot().gc_handle,
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn managed_reference_lifecycle_survives_clone_reload_and_node_round_trip() {
    use std::sync::atomic::Ordering;

    const SCRIPT_NAME: &str = "ScriptTestAssembly.ReferenceLifecycleScript";
    const REFERENCE_NAME: &str = "ScriptTestAssembly.LifecycleReference";
    const COMPLETE_OBSERVATION: i32 = (1 << 6) - 1;

    let _managed_play_guard = MANAGED_PLAY_TEST_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    crate::retain_managed_pinvoke_exports();
    let scripts_dir = build_managed_reference_scripts();
    let field_map = acacia_scripting_core::field_map::load_named_field_map(scripts_dir.path())
        .expect("load Weaver-authored ScriptTestAssembly metadata");
    let script_layout = field_map
        .get_by_name(SCRIPT_NAME)
        .expect("ReferenceLifecycleScript metadata")
        .clone();
    let reference_layout = field_map
        .reference_type_by_name(REFERENCE_NAME)
        .expect("LifecycleReference metadata")
        .field_blob
        .clone();
    let file = managed_reference_node_file(&field_map);

    let mut app = acacia_app::App::new();
    app.add_plugin(acacia_scripting::ScriptingPlugin);
    app.world.insert_resource(field_map);
    let registry = acacia_node::NodeComponentRegistry::new();
    let load = acacia_node::load::load_node_file(&mut app.world, &registry, &file)
        .expect("load managed reference lifecycle node");
    let source = load.root_entities[0];
    assert!(crate::setup_managed_play(&mut app, scripts_dir.path())
        .expect("initialize managed play runtime"));

    let source_state = managed_reference_script_state(&app.world, source, &script_layout);
    assert_eq!(source_state.root, 1);
    assert_eq!(source_state.observation, COMPLETE_OBSERVATION);
    assert_eq!(source_state.awake_count, 1);
    assert_ne!(source_state.generation, 0);
    assert_ne!(source_state.gc_handle, 0);
    let source_snapshot = managed_reference_table_snapshot(&app.world, source);
    assert_eq!(source_snapshot.entries.len(), 2);
    assert_eq!(source_snapshot.entries[0].5, vec![2, 2]);
    assert_eq!(source_snapshot.entries[1].5, vec![1, 1]);
    let source_handles = managed_reference_handles(&app.world, source);
    assert_eq!(source_handles.len(), 2);
    assert!(source_handles.iter().all(|handle| *handle != 0));

    let clone = app
        .world
        .clone_entity_recursive(source, None, None)
        .expect("clone managed reference entity");
    let clone_before_attach = managed_reference_table_snapshot(&app.world, clone);
    assert_ne!(clone_before_attach.owner, source_snapshot.owner);
    assert_eq!(clone_before_attach.entries, source_snapshot.entries);
    assert_eq!(managed_reference_handles(&app.world, clone), vec![0, 0]);
    assert_eq!(
        managed_reference_handles(&app.world, source),
        source_handles
    );
    let clone_attach = attach_pending_managed_scripts_report(&mut app.world);
    assert_eq!(clone_attach.attached, 1);
    assert_eq!(clone_attach.failed, 0);
    let clone_state = managed_reference_script_state(&app.world, clone, &script_layout);
    assert_eq!(clone_state.root, 1);
    assert_eq!(clone_state.observation, COMPLETE_OBSERVATION);
    assert_eq!(clone_state.awake_count, 2);
    assert_eq!(clone_state.generation, source_state.generation);
    assert_ne!(clone_state.gc_handle, 0);
    assert!(managed_reference_handles(&app.world, clone)
        .iter()
        .all(|handle| *handle != 0));
    assert_eq!(
        managed_reference_handles(&app.world, source),
        source_handles
    );

    let root_id = acacia_scripting_core::ReferenceId::new(1).unwrap();
    let original_payload = app
        .world
        .get_component::<acacia_scripting_core::ScriptReferenceTable>(source)
        .unwrap()
        .get(root_id)
        .unwrap()
        .payload()
        .clone();
    let value_field = reference_layout
        .fields
        .iter()
        .find(|field| field.name == "Value")
        .expect("LifecycleReference.Value metadata");
    let mut changed_fixed = original_payload.fixed().to_vec();
    let value_offset = usize::from(value_field.ecs_offset);
    changed_fixed[value_offset..value_offset + 4].copy_from_slice(&33i32.to_le_bytes());
    app.world
        .get_component_mut::<acacia_scripting_core::ScriptReferenceTable>(source)
        .unwrap()
        .replace_payload(
            root_id,
            acacia_scripting_core::ReferencePayload::new(
                changed_fixed,
                original_payload.dynamic().clone(),
            ),
        )
        .expect("mutate source reference payload");
    assert_eq!(
        managed_reference_value(&app.world, source, 1, &reference_layout),
        33
    );
    assert_eq!(
        managed_reference_value(&app.world, clone, 1, &reference_layout),
        11
    );
    app.world
        .get_component_mut::<acacia_scripting_core::ScriptReferenceTable>(source)
        .unwrap()
        .replace_payload(root_id, original_payload)
        .expect("restore source reference payload");

    let saved = acacia_node::save_node(
        &app.world,
        &registry,
        uuid::Uuid::new_v4(),
        "managed-reference-round-trip",
        &[source],
    )
    .expect("save live managed reference node");
    let text = acacia_node::to_toml_string(&saved).expect("serialize managed reference node text");
    let text_file = acacia_node::parse_node_file(&text).expect("parse managed reference node text");
    let packed =
        acacia_node::binary::write_binary(&text_file).expect("pack managed reference node");
    let packed_file =
        acacia_node::binary::read_binary(&packed).expect("read packed managed reference node");
    assert_eq!(packed_file, text_file);
    assert_eq!(packed_file.nodes[0].refs.len(), 2);
    let round_trip =
        acacia_node::instantiate_node_file(&mut app.world, &registry, &packed_file, None)
            .expect("instantiate packed managed reference node");
    let packed_entity = round_trip.root_entities[0];
    let packed_before_attach = managed_reference_table_snapshot(&app.world, packed_entity);
    assert_ne!(packed_before_attach.owner, source_snapshot.owner);
    assert_ne!(packed_before_attach.owner, clone_before_attach.owner);
    assert_eq!(packed_before_attach.entries, source_snapshot.entries);
    assert_eq!(
        managed_reference_handles(&app.world, packed_entity),
        vec![0, 0]
    );
    let packed_attach = attach_pending_managed_scripts_report(&mut app.world);
    assert_eq!(packed_attach.attached, 1);
    assert_eq!(packed_attach.failed, 0);
    let packed_state = managed_reference_script_state(&app.world, packed_entity, &script_layout);
    assert_eq!(packed_state.root, 1);
    assert_eq!(packed_state.observation, COMPLETE_OBSERVATION);
    assert_eq!(packed_state.awake_count, 2);
    assert_eq!(packed_state.generation, source_state.generation);
    assert_ne!(packed_state.gc_handle, 0);

    let entities = [source, clone, packed_entity];
    let states_before_reload =
        entities.map(|entity| managed_reference_script_state(&app.world, entity, &script_layout));
    let tables_before_reload =
        entities.map(|entity| managed_reference_table_snapshot(&app.world, entity));
    for entity in entities {
        assert!(managed_reference_handles(&app.world, entity)
            .iter()
            .all(|handle| *handle != 0));
    }
    install_managed_reference_collection_probe(&mut app.world, MANAGED_REFERENCE_PROBE_RELOAD);
    let reload = crate::reload_managed_play(&mut app.world).expect("full managed play reload");
    assert_eq!(reload.mode, crate::ManagedPlayScriptReloadMode::Full);
    assert_eq!(reload.detached_scripts, 3);
    assert_eq!(reload.reattached_scripts, 3);
    assert_eq!(MANAGED_REFERENCE_COLLECTION_CALLS.load(Ordering::SeqCst), 3);
    assert_eq!(
        MANAGED_REFERENCE_COLLECTION_ENTRIES.load(Ordering::SeqCst),
        6
    );
    assert!(MANAGED_REFERENCE_COLLECTION_INVARIANT.load(Ordering::SeqCst));

    let states_after_reload =
        entities.map(|entity| managed_reference_script_state(&app.world, entity, &script_layout));
    let fresh_generation = states_after_reload[0].generation;
    assert_ne!(fresh_generation, source_state.generation);
    for index in 0..entities.len() {
        let state = states_after_reload[index];
        assert_eq!(state.root, 1);
        assert_eq!(state.observation, COMPLETE_OBSERVATION);
        assert_eq!(
            state.awake_count,
            states_before_reload[index].awake_count + 1
        );
        assert_eq!(state.generation, fresh_generation);
        assert_ne!(state.gc_handle, 0);
        assert_eq!(
            managed_reference_table_snapshot(&app.world, entities[index]),
            tables_before_reload[index]
        );
        assert!(managed_reference_handles(&app.world, entities[index])
            .iter()
            .all(|handle| *handle != 0));
    }

    install_managed_reference_collection_probe(&mut app.world, MANAGED_REFERENCE_PROBE_TEARDOWN);
    for entity in entities {
        assert!(app.world.despawn(entity));
        assert!(!app.world.despawn(entity));
    }
    assert_eq!(MANAGED_REFERENCE_COLLECTION_CALLS.load(Ordering::SeqCst), 3);
    assert_eq!(
        MANAGED_REFERENCE_COLLECTION_ENTRIES.load(Ordering::SeqCst),
        6
    );
    assert!(MANAGED_REFERENCE_COLLECTION_INVARIANT.load(Ordering::SeqCst));
    assert_eq!(
        crate::teardown_managed_play(&mut app.world).expect("shutdown managed play runtime"),
        0
    );
    *MANAGED_REFERENCE_COLLECTION_FORWARD
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
    MANAGED_REFERENCE_COLLECTION_MODE.store(0, Ordering::SeqCst);
}

// Builds the sibling acacia-dylib `test-plugin` fixture (manifest name
// `test_plugin`, exports `add`/`get_value`) and returns its compiled dylib
// path. Mirrors crates/acacia-dylib/tests/phase_gate.rs:5-27.
fn build_fixture() -> std::path::PathBuf {
    let fixture_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../acacia-dylib/tests/fixtures/test-plugin");

    let cargo = env!("CARGO");
    let output = std::process::Command::new(cargo)
        .arg("build")
        .current_dir(&fixture_dir)
        .output()
        .expect("failed to run cargo build");

    assert!(
        output.status.success(),
        "cargo build failed for test-plugin fixture:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );

    acacia_dylib::dylib_output_path(&fixture_dir, "test-plugin", "debug")
}

static PLUGIN_REGISTER_LOG: std::sync::Mutex<Vec<(String, String)>> =
    std::sync::Mutex::new(Vec::new());

// SAFETY: caller passes valid UTF-8 byte slices whose pointers live for the
// duration of the call (matches the real notifier contract).
unsafe extern "C" fn mock_register(
    name_ptr: *const u8,
    name_len: i32,
    path_ptr: *const u8,
    path_len: i32,
) {
    let name = std::str::from_utf8(std::slice::from_raw_parts(name_ptr, name_len as usize))
        .unwrap()
        .to_string();
    let path = std::str::from_utf8(std::slice::from_raw_parts(path_ptr, path_len as usize))
        .unwrap()
        .to_string();
    PLUGIN_REGISTER_LOG.lock().unwrap().push((name, path));
}

#[test]
fn load_native_plugins_loads_and_notifies() {
    let built = build_fixture();
    let filename = acacia_dylib::dylib_filename("test-plugin");

    let data_dir = tempfile::tempdir().expect("tempdir should be created");
    let plugins_dir = data_dir.path().join("plugins");
    std::fs::create_dir_all(&plugins_dir).expect("plugins dir should be created");
    std::fs::copy(&built, plugins_dir.join(&filename)).expect("dylib copy should succeed");

    let rel_path = format!("plugins/{filename}");
    let mut map = std::collections::HashMap::new();
    map.insert("test_plugin".to_string(), rel_path);

    PLUGIN_REGISTER_LOG.lock().unwrap().clear();
    let mut app = App::new();
    app.world
        .insert_resource(acacia_app::app::PluginLibraryNotifier {
            register: Some(mock_register),
            unregister: None,
        });

    load_native_plugins(&mut app, data_dir.path(), &map);

    assert!(
        app.world
            .get_resource::<acacia_app::app::DylibRegistry>()
            .expect("DylibRegistry should exist after loading")
            .is_loaded("test_plugin"),
        "test_plugin should be loaded in the registry"
    );

    let log = PLUGIN_REGISTER_LOG.lock().unwrap();
    assert_eq!(log.len(), 1, "exactly one plugin should be registered");
    assert_eq!(log[0].0, "test_plugin");
    assert!(
        log[0].1.ends_with(&filename),
        "registered path should end with the dylib filename, got {:?}",
        log[0].1
    );
    assert!(
        std::path::Path::new(&log[0].1).is_absolute(),
        "registered path should be absolute, got {:?}",
        log[0].1
    );
}
