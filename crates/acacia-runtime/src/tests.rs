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
fn attach_pending_managed_scripts_consumes_pending_fields() {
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
            .is_none(),
        "pending script fields must be consumed by the attach pass"
    );

    // The per-frame drain must not re-enter managed code once consumed.
    attach_pending_managed_scripts(&mut world);
    assert_eq!(ENTER_CALLS.load(Ordering::SeqCst), 1);
}

#[test]
fn attach_pending_managed_scripts_uses_canonical_name_for_historical_type() {
    use std::alloc::Layout;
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

    let type_id = acacia_scripting_core::ScriptTypeId(script_type_id_from_name(CURRENT_NAME));
    let script_component_id = acacia_core::ComponentTypeId::next_dynamic();
    world.component_registry_mut().register_by_id(
        script_component_id,
        Layout::new::<acacia_scripting_core::ScriptSlot>(),
        None,
        None,
        "ScriptSlot",
    );
    let mut script_types = acacia_scripting_core::ScriptTypeMap::new();
    script_types.register(
        type_id,
        CURRENT_NAME.to_owned(),
        acacia_scripting_core::CallbackMask::NONE,
        script_component_id,
    );
    world.insert_resource(script_types);

    let mut field_map = acacia_scripting::field_map::FieldMapResource::from_entries(vec![
        acacia_scripting::field_map::FieldBlobEntry {
            type_id: type_id.0,
            type_aliases: vec![script_type_id_from_name(LEGACY_NAME)],
            blob_size: 0,
            blob_alignment: 1,
            fields: vec![],
            dynamic_fields: vec![],
            default_blob: vec![],
            dynamic_defaults: vec![],
        },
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
    assert!(world.has_component_by_id(entity, script_component_id));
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
        acacia_scripting::field_map::FieldBlobEntry {
            type_id: current_id,
            type_aliases: vec![script_type_id_from_name(LEGACY_NAME)],
            blob_size: 0,
            blob_alignment: 1,
            fields: vec![],
            dynamic_fields: vec![],
            default_blob: vec![],
            dynamic_defaults: vec![],
        },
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
    assert!(world
        .get_component::<acacia_scripting_core::PendingScriptFields>(entity)
        .is_none());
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
        // Return no shells: the attach pass still consumes pending, and this test
        // asserts on the instantiation *request*, not on managed shell creation
        // (which requires the real managed runtime).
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

    // The attach pass consumed pending on BOTH entities.
    assert!(world
        .get_component::<acacia_scripting_core::PendingScriptFields>(source)
        .is_none());
    assert!(world
        .get_component::<acacia_scripting_core::PendingScriptFields>(clone)
        .is_none());
}

#[test]
fn attach_pending_managed_scripts_hydrates_authored_field_blob_in_native_storage() {
    use std::alloc::Layout;

    const SCRIPT_NAME: &str = "Game.Scripts.Spawned";
    const ASSET_ID: &str = "00000000-0000-0000-0000-000000000001";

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
                drop(Vec::from_raw_parts(ptr, 32, 32));
            }
        }
    }
    let mut world = acacia_ecs::World::new();
    world.insert_resource(acacia_scripting::dispatch::ManagedPlayDispatcher {
        enter: fake_enter,
        exit: None,
        free: fake_free,
        apply_project_renderer: None,
    });

    let type_id = acacia_scripting_core::ScriptTypeId(script_type_id_from_name(SCRIPT_NAME));
    let script_component_id = acacia_core::ComponentTypeId::next_dynamic();
    world.component_registry_mut().register_by_id(
        script_component_id,
        Layout::new::<acacia_scripting_core::ScriptSlot>(),
        None,
        None,
        "ScriptSlot",
    );
    let blob_component_id = acacia_core::ComponentTypeId::next_dynamic();
    world.component_registry_mut().register_by_id(
        blob_component_id,
        Layout::from_size_align(16, 1).unwrap(),
        None,
        None,
        "ScriptFieldBlob",
    );

    let mut script_types = acacia_scripting_core::ScriptTypeMap::new();
    script_types.register(
        type_id,
        SCRIPT_NAME.to_string(),
        acacia_scripting_core::CallbackMask::NONE,
        script_component_id,
    );
    script_types.register_field_blob(type_id, blob_component_id, 16, 16);
    world.insert_resource(script_types);

    let mut field_map = acacia_scripting::field_map::FieldMapResource::from_entries(vec![
        acacia_scripting::field_map::FieldBlobEntry {
            type_id: type_id.0,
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
    assert!(
        world
            .get_component::<acacia_scripting_core::PendingScriptFields>(entity)
            .is_none(),
        "pending script fields must still be consumed after attach"
    );
    let expected = uuid::Uuid::parse_str(ASSET_ID).unwrap();
    let blob_ptr = unsafe {
        world
            .get_component_ptr_mut_by_id(entity, blob_component_id)
            .expect("attach must materialize the native field blob")
    };
    let blob = unsafe { std::slice::from_raw_parts(blob_ptr as *const u8, 16) };
    assert_eq!(
        blob,
        expected.as_bytes(),
        "authored fields must hydrate directly into native ECS storage"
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
                "Game.Scripts.Spawned on entity {entity_bits:#x}: managed play enter did not return an instance"
            )]
        );
}

#[test]
fn attach_pending_managed_scripts_names_native_attach_failures() {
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
                drop(Vec::from_raw_parts(ptr, 32, 32));
            }
        }
    }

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
            report.failed_details,
            vec![format!(
                "Game.Scripts.Spawned on entity {entity_bits:#x}: ScriptNotFound: script type not registered"
            )]
        );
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
        "web_managed_on_awake",
        "__acaciaManagedInit",
    ] {
        assert!(
            managed_src.contains(token),
            "web managed module must own `{token}`"
        );
    }
    assert!(
        !web_src.contains("fn web_managed_on_awake"),
        "web boot module must not own browser managed callback adapters"
    );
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
