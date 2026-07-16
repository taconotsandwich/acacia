use super::*;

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
    world.insert_resource(acacia_script_cs::dispatch::ManagedPlayDispatcher {
        enter: fake_enter,
        begin_generation: noop_managed_play_transition,
        begin_exit: noop_managed_play_transition,
        exit: noop_managed_play_transition,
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
    world.insert_resource(acacia_script_cs::dispatch::ManagedPlayDispatcher {
        enter: fake_enter,
        begin_generation: noop_managed_play_transition,
        begin_exit: noop_managed_play_transition,
        exit: noop_managed_play_transition,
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
