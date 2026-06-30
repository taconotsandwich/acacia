use acacia_app::{App, MinimalPlugins};

// Generated FFI-export retention: defines `retain_generated_ffi_exports()`,
// which references every API-described `#[no_mangle]` export so the linker
// keeps it available for managed P/Invoke resolution. Regenerate with
// acacia-bindgen (see emit_rust_ffi_retain).
include!("../../../bindings/output/ffi_retain.rs");

#[cfg(all(not(target_arch = "wasm32"), not(target_os = "android")))]
pub fn init_logging() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .try_init();
}

// On Android stdout/stderr are discarded, so route `tracing` through the
// system log (`liblog`) where it surfaces in `adb logcat`.
#[cfg(target_os = "android")]
pub fn init_logging() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_ansi(false)
        .with_writer(logcat::MakeLogcatWriter)
        .try_init();
}

#[cfg(target_arch = "wasm32")]
pub fn init_logging() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_ansi(false)
        .without_time()
        .with_writer(web_console::MakeWebConsoleWriter)
        .try_init();
}

#[cfg(target_arch = "wasm32")]
mod web_console {
    use std::io::{self, Write};

    use tracing_subscriber::fmt::MakeWriter;

    pub struct MakeWebConsoleWriter;

    impl<'a> MakeWriter<'a> for MakeWebConsoleWriter {
        type Writer = WebConsoleWriter;

        fn make_writer(&'a self) -> Self::Writer {
            WebConsoleWriter { buf: Vec::new() }
        }
    }

    pub struct WebConsoleWriter {
        buf: Vec<u8>,
    }

    impl Write for WebConsoleWriter {
        fn write(&mut self, data: &[u8]) -> io::Result<usize> {
            self.buf.extend_from_slice(data);
            Ok(data.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl Drop for WebConsoleWriter {
        fn drop(&mut self) {
            if self.buf.is_empty() {
                return;
            }
            while matches!(self.buf.last(), Some(b'\n' | b'\r')) {
                self.buf.pop();
            }
            if self.buf.is_empty() {
                return;
            }
            let message = String::from_utf8_lossy(&self.buf);
            web_sys::console::log_1(&message.as_ref().into());
        }
    }
}

/// Bridges `tracing` formatted output to the Android system log so it is
/// visible through `adb logcat`. Each event is buffered and emitted as a single
/// `__android_log_write` call when the per-event writer is dropped.
#[cfg(target_os = "android")]
mod logcat {
    use std::ffi::{c_char, c_int, CString};
    use std::io::{self, Write};

    use tracing_subscriber::fmt::MakeWriter;

    // ANDROID_LOG_INFO from <android/log.h>.
    const ANDROID_LOG_INFO: c_int = 4;
    const TAG: &[u8] = b"acacia\0";

    #[link(name = "log")]
    extern "C" {
        fn __android_log_write(prio: c_int, tag: *const c_char, text: *const c_char) -> c_int;
    }

    pub struct LogcatWriter {
        buf: Vec<u8>,
    }

    impl Write for LogcatWriter {
        fn write(&mut self, data: &[u8]) -> io::Result<usize> {
            self.buf.extend_from_slice(data);
            Ok(data.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl Drop for LogcatWriter {
        fn drop(&mut self) {
            if self.buf.is_empty() {
                return;
            }
            // logcat appends its own newline; drop trailing line breaks.
            while matches!(self.buf.last(), Some(b'\n' | b'\r')) {
                self.buf.pop();
            }
            // Interior NULs would truncate the C string passed to liblog.
            for byte in &mut self.buf {
                if *byte == 0 {
                    *byte = b' ';
                }
            }
            if let Ok(message) = CString::new(std::mem::take(&mut self.buf)) {
                // SAFETY: `TAG` is NUL-terminated and `message` is a valid
                // NUL-terminated C string; liblog copies both.
                unsafe {
                    __android_log_write(
                        ANDROID_LOG_INFO,
                        TAG.as_ptr() as *const c_char,
                        message.as_ptr(),
                    );
                }
            }
        }
    }

    pub struct MakeLogcatWriter;

    impl<'a> MakeWriter<'a> for MakeLogcatWriter {
        type Writer = LogcatWriter;

        fn make_writer(&'a self) -> Self::Writer {
            LogcatWriter { buf: Vec::new() }
        }
    }
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn acacia_web_bridge_alloc(size: u32, align: u32) -> u32 {
    if size == 0 {
        return 0;
    }
    let Some(layout) = web_bridge_layout(size, align) else {
        wasm_bindgen::throw_str("invalid Acacia web bridge allocation layout");
    };
    let ptr = unsafe { std::alloc::alloc(layout) };
    if ptr.is_null() {
        std::alloc::handle_alloc_error(layout);
    }
    ptr as u32
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn acacia_web_bridge_free(ptr: u32, size: u32, align: u32) {
    if ptr == 0 || size == 0 {
        return;
    }
    let Some(layout) = web_bridge_layout(size, align) else {
        wasm_bindgen::throw_str("invalid Acacia web bridge free layout");
    };
    unsafe {
        std::alloc::dealloc(ptr as usize as *mut u8, layout);
    }
}

#[cfg(target_arch = "wasm32")]
fn web_bridge_layout(size: u32, align: u32) -> Option<std::alloc::Layout> {
    std::alloc::Layout::from_size_align(size as usize, align.max(1) as usize).ok()
}

pub fn build_app() -> App {
    retain_managed_pinvoke_exports();
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    #[cfg(not(target_arch = "wasm32"))]
    {
        // Resolve packages before assembling render plugins so a 2D-only
        // project can skip the 3D material pipelines entirely.
        // Those pipelines bind up to 6 descriptor sets, exceeding the
        // `maxBoundDescriptorSets` minimum of 4 that mobile Vulkan -- and the
        // Android emulator's SwiftShader device -- enforce. Mirrors the 2D-only
        // branch of `build_web_app`.
        let config = discover_data_dir()
            .map(|dir| RuntimeConfig::load(&dir).unwrap_or_default())
            .unwrap_or_default();
        add_platform_plugins_for_config(&mut app, &config);
        boot_project(&mut app);
    }
    #[cfg(target_arch = "wasm32")]
    add_platform_plugins(&mut app);
    app
}

/// Retain the native FFI surface in host binaries that initialize managed
/// Acacia scripts in-process.
pub fn retain_managed_pinvoke_exports() {
    use std::hint::black_box;

    macro_rules! retain {
        ($symbol:path) => {
            black_box($symbol as *const () as usize);
        };
    }

    // Sentinel probed by the managed NativeLibraryResolver to confirm the
    // current process image carries the live FFI surface. Must stay in the
    // dynamic symbol table; see crates/acacia-scripting-core/src/host_marker.rs.
    #[cfg(not(target_arch = "wasm32"))]
    retain!(acacia_scripting::acacia_ffi_main_program_marker);

    // The bulk of the FFI surface is described by the acacia-bindgen API
    // descriptors; retention for it is generated into
    // bindings/output/ffi_retain.rs. Symbol-name based, so it can never drift
    // from the engine's Rust module tree the way this hand-list used to.
    retain_generated_ffi_exports();

    // Supplement: FFI exports not (yet) in the API model -- audio, 2D sprite,
    // and networking surfaces. Retain these the legacy way until they are
    // migrated into the descriptors.
    #[cfg(feature = "acacia-audio")]
    {
        retain!(acacia_scripting::ffi::audio::acacia_audio_play);
        retain!(acacia_scripting::ffi::audio::acacia_audio_play_at);
        retain!(acacia_scripting::ffi::audio::acacia_audio_play_at_2d);
        retain!(acacia_scripting::ffi::audio_voice::acacia_audio_voice_set_pan);
        retain!(acacia_scripting::ffi::audio_voice::acacia_audio_voice_get_pan);
        retain!(acacia_scripting::ffi::audio_voice::acacia_audio_voice_get_state);
        retain!(acacia_scripting::ffi::audio_mixer::acacia_audio_mixer_set_bus_paused);
        retain!(acacia_scripting::ffi::audio_mixer::acacia_audio_mixer_get_bus_paused);
        retain!(acacia_scripting::ffi::audio_source::acacia_audio_source3d_add);
        retain!(acacia_scripting::ffi::audio_source::acacia_audio_source3d_play);
        retain!(acacia_scripting::ffi::audio_source::acacia_audio_source3d_set_sound);
        retain!(acacia_scripting::ffi::audio_source::acacia_audio_source3d_clear_sound);
        retain!(acacia_scripting::ffi::audio_source::acacia_audio_source3d_has_sound);
        retain!(acacia_scripting::ffi::audio_source::acacia_audio_source3d_pause_all);
        retain!(acacia_scripting::ffi::audio_source::acacia_audio_source3d_resume_all);
        retain!(acacia_scripting::ffi::audio_source::acacia_audio_source2d_add);
        retain!(acacia_scripting::ffi::audio_source::acacia_audio_source2d_play);
        retain!(acacia_scripting::ffi::audio_source::acacia_audio_source2d_set_sound);
        retain!(acacia_scripting::ffi::audio_source::acacia_audio_source2d_clear_sound);
        retain!(acacia_scripting::ffi::audio_source::acacia_audio_source2d_has_sound);
        retain!(acacia_scripting::ffi::audio_source::acacia_audio_source2d_pause_all);
        retain!(acacia_scripting::ffi::audio_source::acacia_audio_source2d_resume_all);
    }
    #[cfg(feature = "acacia-render2d")]
    {
        retain!(
            acacia_scripting::ffi::sprite_renderer::acacia_render2d_sprite_renderer2d_set_flip_x
        );
        retain!(
            acacia_scripting::ffi::sprite_renderer::acacia_render2d_sprite_renderer2d_set_flip_y
        );
        retain!(
            acacia_scripting::ffi::sprite_renderer::acacia_render2d_sprite_renderer2d_get_flip_x
        );
        retain!(
            acacia_scripting::ffi::sprite_renderer::acacia_render2d_sprite_renderer2d_get_flip_y
        );
        retain!(
            acacia_scripting::ffi::sprite_renderer::acacia_render2d_sprite_renderer2d_set_visible
        );
        retain!(
            acacia_scripting::ffi::sprite_renderer::acacia_render2d_sprite_renderer2d_get_visible
        );
        retain!(acacia_scripting::ffi::sprite_renderer::acacia_render2d_sprite_renderer2d_set_sorting_order);
        retain!(acacia_scripting::ffi::sprite_renderer::acacia_render2d_sprite_renderer2d_get_sorting_order);
    }
    #[cfg(feature = "acacia-physics2d")]
    {
        retain!(acacia_physics2d::ffi::acacia_entity_get_layers_2d);
        retain!(acacia_physics2d::ffi::acacia_entity_set_layers_2d);
        retain!(acacia_physics2d::ffi::acacia_collision_matrix_2d_get);
        retain!(acacia_physics2d::ffi::acacia_collision_matrix_2d_set);
        retain!(acacia_physics2d::ffi::acacia_collision_matrix_2d_enable);
        retain!(acacia_physics2d::ffi::acacia_collision_matrix_2d_disable);
    }
    #[cfg(feature = "internal-particles")]
    {
        retain!(acacia_scripting::ffi::particle_events::acacia_particle_death_events_read);
        retain!(acacia_scripting::ffi::particle_events::acacia_particle_collision_events_read);
    }
    // Terrain tile content surface. Modeled in `api/terrain.toml` for C#
    // binding generation, but the generated `ffi_retain.rs` is stale and does
    // not yet cover terrain, so these are pinned here alongside the other
    // hand-supplemented exports to survive the AOT-linked mobile targets.
    #[cfg(feature = "acacia-terrain")]
    {
        retain!(acacia_scripting::ffi::terrain::acacia_terrain_create_tile);
        retain!(acacia_scripting::ffi::terrain::acacia_terrain_update_tile);
        retain!(acacia_scripting::ffi::terrain::acacia_terrain_write_heights);
        retain!(acacia_scripting::ffi::terrain::acacia_terrain_read_heights);
        retain!(acacia_scripting::ffi::terrain::acacia_terrain_release_tile);
        retain!(acacia_scripting::ffi::terrain::acacia_terrain_get_tile_state);
    }
    #[cfg(all(not(target_arch = "wasm32"), feature = "acacia-net"))]
    {
        retain!(acacia_net::ffi::acacia_net_message_type_id_from_path);
        retain!(acacia_net::ffi::acacia_net_listen);
        retain!(acacia_net::ffi::acacia_net_connect);
        retain!(acacia_net::ffi::acacia_net_disconnect);
        retain!(acacia_net::ffi::acacia_net_connections);
        retain!(acacia_net::ffi::acacia_net_register_send);
        retain!(acacia_net::ffi::acacia_net_register_recv);
        retain!(acacia_net::ffi::acacia_net_send_bytes);
        retain!(acacia_net::ffi::acacia_net_broadcast_bytes);
        retain!(acacia_net::ffi::acacia_net_inbox_drain);
        retain!(acacia_net::ffi::acacia_net_inbox_len);
        retain!(acacia_net::ffi::acacia_net_drain_events);
        retain!(acacia_net::ffi::acacia_net_rpc_send);
    }
}

#[cfg(target_arch = "wasm32")]
fn add_platform_plugins(app: &mut App) {
    let config = RuntimeConfig::default_3d();
    add_platform_plugins_for_config(app, &config);
}

fn add_platform_plugins_for_config(app: &mut App, config: &RuntimeConfig) {
    #[cfg(all(feature = "acacia-render2d", not(feature = "server")))]
    if config.is_2d_only() {
        add_platform_plugins_before_render_core(app, config);
        app.add_plugin(acacia_render::RenderCorePlugin);
        #[cfg(all(
            not(target_arch = "wasm32"),
            feature = "acacia-render",
            not(feature = "server")
        ))]
        app.add_plugin(acacia_gpu::GpuPlugin);
        add_2d_render_pipeline(app);
        apply_runtime_config(app, config);
        add_2d_tail_plugins(app, config);
        return;
    }

    add_platform_plugins_before_gpu(app, config);
    #[cfg(all(
        not(target_arch = "wasm32"),
        feature = "acacia-render",
        not(feature = "server")
    ))]
    app.add_plugin(acacia_gpu::GpuPlugin);
    add_platform_plugins_after_gpu(app, config);
    apply_runtime_config(app, config);
}

fn add_platform_plugins_before_gpu(app: &mut App, config: &RuntimeConfig) {
    let _ = config;

    add_platform_plugins_before_render_core(app, config);
    #[cfg(all(feature = "acacia-render", not(feature = "server")))]
    if config.has_rendering() {
        app.add_plugin(acacia_render::RenderGraphPlugin);
    }
}

fn add_platform_plugins_before_render_core(app: &mut App, config: &RuntimeConfig) {
    let _ = config;

    app.add_plugin(acacia_node::NodePlugin);
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    app.add_plugin(acacia_scripting::ScriptingPlugin);
    #[cfg(all(feature = "acacia-render", not(feature = "server")))]
    if config.has_rendering() {
        app.add_plugin(acacia_mesh::MeshPlugin);
        app.add_plugin(acacia_image::ImagePlugin);
    }
    #[cfg(all(feature = "acacia-input", not(feature = "server")))]
    if config.has_package("acacia-input") {
        app.add_plugin(acacia_input::InputPlugin);
    }
    #[cfg(feature = "internal-physics")]
    if config.has_physics() {
        app.add_plugin(acacia_physics::PhysicsPlugin);
    }
    #[cfg(feature = "acacia-terrain")]
    if config.has_package("acacia-terrain") {
        app.add_plugin(acacia_terrain::TerrainPlugin);
    }
    #[cfg(all(feature = "acacia-animation", not(feature = "acacia-render3d")))]
    if config.has_package("acacia-animation") {
        app.add_plugin(acacia_animation::AnimationRuntimePlugin);
    }
    #[cfg(all(feature = "acacia-animation", feature = "acacia-render3d"))]
    if config.has_package("acacia-animation") && !config.has_package("acacia-render3d") {
        app.add_plugin(acacia_animation::AnimationRuntimePlugin);
    }
    #[cfg(feature = "acacia-cloth")]
    if config.has_package("acacia-cloth") {
        app.add_plugin(acacia_cloth::ClothPlugin);
    }
    #[cfg(feature = "acacia-camera")]
    if config.has_package("acacia-camera") {
        app.add_plugin(acacia_tween::TweenPlugin::default());
    }
    #[cfg(all(feature = "acacia-audio", not(feature = "server")))]
    if config.has_package("acacia-audio") {
        #[cfg(not(target_arch = "wasm32"))]
        app.add_plugin(acacia_audio::AudioPlugin);
        #[cfg(target_arch = "wasm32")]
        app.add_plugin(acacia_audio::AudioPlugin::without_output());
    }
    // `VfxPlugin` needs only the `AssetServer` (for effect resolution, set up
    // by `AssetLoaderPlugin`) and registers the `ParticleEmitter` component
    // descriptors before the startup world loads. Render wiring lives in a
    // separate `VfxRenderPlugin` that runs after the geometry render plugins.
    #[cfg(feature = "internal-particles")]
    if config.has_particles() {
        app.add_plugin(acacia_vfx::VfxPlugin);
    }
    // `VideoPlugin` is data-only (registers the `VideoClip` loader and the
    // `VideoPlayer` node descriptor). It MUST run before the startup scene
    // loads: `canonicalize`/`deserialize_node_components` drops any component
    // with no registered descriptor, so without this a built game would fail to
    // load a scene authored with a `VideoPlayer`. The fullscreen-cutscene render
    // splice lives in the separate `VideoCutsceneRenderPlugin` (tail plugins).
    #[cfg(all(feature = "acacia-video", not(feature = "server")))]
    if config.has_package("acacia-video") {
        app.add_plugin(acacia_video::VideoPlugin);
    }
}

fn add_platform_plugins_after_gpu(app: &mut App, config: &RuntimeConfig) {
    add_platform_render_plugins_after_gpu(app, config);
    add_platform_tail_plugins(app, config);
}

fn add_platform_render_plugins_after_gpu(app: &mut App, config: &RuntimeConfig) {
    let _ = (&mut *app, config);

    #[cfg(all(feature = "acacia-render3d", not(feature = "server")))]
    if config.has_package("acacia-render3d") {
        app.add_plugin(acacia_material::UnlitPlugin);
        app.add_plugin(acacia_material::LitPlugin);
        app.add_plugin(acacia_material::PbrPlugin);
    }
    #[cfg(all(feature = "acacia-terrain", not(feature = "server")))]
    if config.has_package("acacia-terrain") {
        app.add_plugin(acacia_terrain::TerrainRenderPlugin);
    }
    #[cfg(all(
        feature = "acacia-animation",
        feature = "acacia-render3d",
        not(feature = "server")
    ))]
    if config.has_package("acacia-animation") && config.has_package("acacia-render3d") {
        app.add_plugin(acacia_animation::AnimationPlugin);
    }
    // `VfxRenderPlugin` appends the vfx billboard feature after the geometry
    // passes that produce the `"depth"` slot (the GBuffer from `UnlitPlugin` /
    // `TerrainRenderPlugin`) and before the UI features, so particles
    // depth-test against the world and draw under the HUD.
    #[cfg(all(feature = "internal-particles", not(feature = "server")))]
    if config.has_particles() {
        app.add_plugin(acacia_vfx::VfxRenderPlugin);
    }
}

fn add_platform_tail_plugins(app: &mut App, config: &RuntimeConfig) {
    let _ = (&mut *app, config);

    #[cfg(all(feature = "acacia-ui", not(feature = "server")))]
    if config.has_package("acacia-ui") {
        app.add_plugin(acacia_ui::UiPlugin);
    }
    // After `UiPlugin` so `ui_overlay` already exists: the cutscene splices in
    // just before it, yielding `tonemap -> video_cutscene -> ui_overlay` so a
    // `CameraNearPlane` video draws over the scene but under the HUD. No-op
    // (warns) if no `RenderPipeline` is present.
    #[cfg(all(feature = "acacia-video", not(feature = "server")))]
    if config.has_package("acacia-video") {
        app.add_plugin(acacia_video::VideoCutsceneRenderPlugin::ldr());
    }
    #[cfg(all(feature = "internal-window", not(feature = "server")))]
    if config.has_window_output() {
        app.add_plugin(acacia_winit::WinitPlugin);
    }
}

/// Tail plugins for the 2D-only render path: the UI overlays the 2D
/// pipeline's graph-output target, then windowing closes out the plugin set.
/// Shared by the native and web 2D-only boot paths.
#[cfg(all(feature = "acacia-render2d", not(feature = "server")))]
fn add_2d_tail_plugins(app: &mut App, config: &RuntimeConfig) {
    let _ = (&mut *app, config);

    #[cfg(feature = "acacia-ui")]
    if config.has_package("acacia-ui") {
        app.add_plugin(acacia_ui::UiPlugin::with_overlay_target(
            acacia_render::FRAME_TARGET_GRAPH_OUTPUT,
        ));
    }
    // Same as the 3D tail: splice the cutscene under the UI overlay so a 2D
    // project with a `CameraNearPlane` video also presents it.
    #[cfg(feature = "acacia-video")]
    if config.has_package("acacia-video") {
        app.add_plugin(acacia_video::VideoCutsceneRenderPlugin::new(
            acacia_render::FRAME_TARGET_GRAPH_OUTPUT,
        ));
    }
    #[cfg(feature = "internal-window")]
    if config.has_window_output() {
        app.add_plugin(acacia_winit::WinitPlugin);
    }
}

/// Install the 2D render pipeline used when a project skips the 3D material
/// plugins. Creates the `RenderPipeline` resource (if absent) and drives it
/// each frame from `Phase::Render`. Shared by the native and web 2D-only boot
/// paths; must run before the `2D` plugin group so the sprite/tilemap render
/// features have a `RenderPipeline` to register into.
#[cfg(all(feature = "acacia-render2d", not(feature = "server")))]
fn add_2d_render_pipeline(app: &mut App) {
    if app
        .world
        .get_resource::<acacia_render::RenderPipeline>()
        .is_none()
    {
        app.add_resource(acacia_render::RenderPipeline::new());
    }
    app.schedule.add_exclusive_system(
        acacia_ecs::Phase::Render,
        acacia_material::render_pipeline_system,
    );
}

fn apply_runtime_config(app: &mut App, config: &RuntimeConfig) {
    let _ = (&mut *app, config);

    #[cfg(feature = "acacia-render2d")]
    if config.has_package("acacia-render2d") {
        tracing::info!("registering acacia-render2d package plugins");
        if let Some(angle) = config.isometric_angle {
            tracing::info!("installing IsometricProjection({angle} deg) from acacia.toml");
            app.add_resource(acacia_render2d::IsometricProjection::from_angle_degrees(
                angle,
            ));
        }
        if let Some(scale) = config.y_sort_scale {
            tracing::info!("installing YSortScale({scale}) from acacia.toml");
            app.add_resource(acacia_render2d::YSortScale(scale));
        }
        app.add_plugin(acacia_render2d::SpritePlugin);
        // Mirror the windowing layer's surface size into the sprite
        // `ScreenSize` resource so `prepare_sprite_view_uniform_system`
        // computes a non-degenerate ortho projection.
        #[cfg(all(feature = "internal-window", not(feature = "server")))]
        app.add_exclusive_system(acacia_ecs::Phase::EarlyUpdate, sync_screen_size_from_window);
    }
    #[cfg(feature = "acacia-physics2d")]
    if config.has_package("acacia-physics2d") {
        app.add_plugin(acacia_physics2d::Physics2DPlugin);
    }
    #[cfg(all(feature = "acacia-render2d", not(feature = "server")))]
    if config.has_package("acacia-render2d") {
        app.add_plugin(acacia_tilemap::TilemapPlugin);
        app.add_plugin(acacia_tilemap::TilemapRenderPlugin);
    }
    #[cfg(all(feature = "acacia-render2d", not(feature = "server")))]
    if config.has_package("acacia-render2d") {
        app.add_plugin(acacia_light2d::Light2DPlugin);
    }
    #[cfg(all(feature = "acacia-render2d", not(feature = "server")))]
    if config.has_package("acacia-render2d") {
        app.add_plugin(acacia_render2d::SpriteRenderPlugin);
    }
}

#[cfg(all(
    feature = "acacia-render2d",
    feature = "internal-window",
    not(feature = "server")
))]
fn sync_screen_size_from_window(world: &mut acacia_ecs::World) {
    let Some(window) = world.get_resource::<acacia_window::WindowState>() else {
        return;
    };
    let width = window.width;
    let height = window.height;
    if width == 0 || height == 0 {
        return;
    }
    let needs_update = world
        .get_resource::<acacia_render2d::ScreenSize>()
        .map(|s| s.width != width || s.height != height)
        .unwrap_or(true);
    if needs_update {
        world.insert_resource(acacia_render2d::ScreenSize { width, height });
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn boot_project(app: &mut App) {
    let Some(data_dir) = discover_data_dir() else {
        tracing::info!("acacia runtime data directory not found; starting default world");
        ensure_visible_world(app);
        return;
    };

    let config = match RuntimeConfig::load(&data_dir) {
        Ok(config) => config,
        Err(err) => {
            tracing::warn!(
                "failed to load runtime metadata from {}: {err}",
                data_dir.display()
            );
            RuntimeConfig::default()
        }
    };
    if !config.project_name.is_empty() {
        tracing::info!("starting Acacia project '{}'", config.project_name);
        #[cfg(feature = "internal-window")]
        if let Some(window) = app.world.get_resource_mut::<acacia_window::WindowState>() {
            window.title = config.project_name.clone();
        }
    }

    configure_persistence(app, &config);
    mount_asset_data(app, &data_dir);
    // Apply project settings (e.g. the InputSettings action map) from
    // `<data_dir>/ProjectSettings/*.acaciadata`. The CLI stages this directory
    // under `data/` so the action-map lookups (`Input.ResolveAction`) used by
    // gameplay scripts resolve against the project's authored bindings instead
    // of defaults. `load_all_settings` scans `<project_path>/ProjectSettings/`,
    // so the directory that *contains* `ProjectSettings/` is `data_dir`.
    acacia_app::load_all_settings(&mut app.world, &data_dir);
    #[cfg(feature = "acacia-audio")]
    if app
        .world
        .get_resource::<acacia_audio::AudioConfig>()
        .is_some()
    {
        acacia_audio::refresh_audio_mixer_state(&mut app.world);
    }
    #[cfg(not(target_arch = "wasm32"))]
    load_managed_scripts(app, &data_dir);
    // Load native C-ABI plugin dylibs after the scripting host wired the
    // `PluginLibraryNotifier`, so each load notifies the C# DllImport resolver.
    #[cfg(not(target_arch = "wasm32"))]
    load_native_plugins(app, &data_dir, &config.native_plugins);
    // RELEASE static linking: plugins force-linked into the host executable
    // have no dylib to load -- register them with the C# resolver under the
    // `@main` sentinel so `[DllImport("plugin")]` resolves to this process.
    #[cfg(not(target_arch = "wasm32"))]
    register_static_native_plugins(app, &config.static_native_plugins);
    // Pre-populate DataBridge with every .acaciadata before scripts run so
    // Assets.Load<T : AcaciaData> from inside Update short-circuits at
    // DataBridge.GetCached and avoids the nested-FFI world-borrow path.
    // Ordering: must run after load_managed_scripts (DataBridge needs its
    // RegisterDataType calls) and before load_startup_node / script attach.
    #[cfg(not(target_arch = "wasm32"))]
    acacia_scripting::ffi::data_asset::pre_cache_acaciadata(&mut app.world, None);
    // Cache C#-consumed project settings (e.g. the render pipeline asset) into the
    // managed DataBridge under their `settings://<stem>` stable ids. Native settings
    // were already applied as resources by `load_all_settings`, but settings with no
    // native provider are not in the asset catalog and would otherwise never reach
    // `ProjectSettings.Get<T>()`. Must run before the renderer merge below, which
    // resolves the project's configured renderer through that managed lookup.
    #[cfg(not(target_arch = "wasm32"))]
    acacia_scripting::ffi::data_asset::pre_cache_project_settings(&mut app.world, &data_dir);
    // Additive startup merge: layer the project's authored 3D renderer asset
    // onto the plugin-assembled pipeline. Runs after the asset cache is
    // populated (so the renderer + feature assets resolve out of
    // `DataBridge.GetCached`) and before the startup node / first frame. A
    // clean no-op when no renderer is configured; a loud, fatal-looking error
    // on mismatch/unknown feature.
    #[cfg(not(target_arch = "wasm32"))]
    apply_project_renderer_merge(&mut app.world, &config);
    load_startup_node(app, &data_dir, &config);
    #[cfg(not(target_arch = "wasm32"))]
    attach_pending_managed_scripts(&mut app.world);
    // Node assets spawned at runtime carry the same PendingScriptFields the
    // boot pass above drains; drain again at end of frame so their authored
    // scripts attach. PostRender runs after every script dispatch phase, so a
    // spawn from any lifecycle callback is picked up the same frame.
    #[cfg(not(target_arch = "wasm32"))]
    app.add_exclusive_system(
        acacia_ecs::Phase::PostRender,
        attach_pending_managed_scripts,
    );
    ensure_visible_world(app);
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RuntimeConfig {
    #[serde(default)]
    project_name: String,
    #[serde(default)]
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    startup_world: Option<String>,
    #[serde(default)]
    startup_node_bin: Option<String>,
    /// Engine package IDs enabled for this build. Populated by the CLI from
    /// `acacia.toml`'s `[engine.packages].enabled` after dependency closure.
    #[serde(default)]
    engine_packages: Vec<String>,
    /// Data-dir-relative ProjectSettings files to fetch on browser builds,
    /// populated by the CLI. Native builds continue scanning ProjectSettings/.
    #[serde(default)]
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    project_settings: Vec<String>,
    /// Project-configured iso projection angle in degrees, sourced from
    /// `acacia.toml`'s `[rendering_2d].isometric_angle`. The runtime
    /// installs `IsometricProjection::from_angle_degrees(angle)` before
    /// `SpritePlugin` runs when the `acacia-render2d` package is enabled.
    #[serde(default)]
    #[cfg_attr(not(feature = "acacia-render2d"), allow(dead_code))]
    isometric_angle: Option<f32>,
    /// Project-configured YSort/IsometricSort depth scale, sourced from
    /// `acacia.toml`'s `[rendering_2d].y_sort_scale`. The runtime installs
    /// `YSortScale(scale)` before `SpritePlugin` runs when the `rendering-2d`
    /// package is enabled.
    #[serde(default)]
    #[cfg_attr(not(feature = "acacia-render2d"), allow(dead_code))]
    y_sort_scale: Option<f32>,
    #[serde(default = "default_max_save_slots")]
    max_save_slots: u32,
    #[serde(default = "default_persistence_encryption")]
    persistence_encryption: String,
    #[serde(default = "default_persistence_integrity")]
    persistence_integrity: String,
    #[serde(default)]
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    persistence_secret_key_env: Option<String>,
    /// RELEASE static-linked native plugin names. In release builds the CLI
    /// compiles each native plugin as a `staticlib` and force-links it into the
    /// host executable instead of shipping a dylib, so these have no path:
    /// they are registered with the C# DllImport resolver under the `@main`
    /// sentinel. Populated by the CLI from `acacia.toml`'s `[native_plugins]`
    /// on release builds; empty for dev builds.
    #[serde(default)]
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    static_native_plugins: Vec<String>,
    /// Native C-ABI plugin dylibs to load at boot, keyed by manifest name.
    /// Each value is a data-dir-relative path to the compiled dylib. Populated
    /// by the CLI from `acacia.toml`'s `[native_plugins]`. Loaded (and watched
    /// for hot-reload) by `load_native_plugins`.
    #[serde(default)]
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    native_plugins: std::collections::HashMap<String, String>,
}

impl Default for RuntimeConfig {
    fn default() -> Self {
        Self {
            project_name: String::new(),
            startup_world: None,
            startup_node_bin: None,
            engine_packages: vec!["acacia-core".to_string()],
            project_settings: Vec::new(),
            isometric_angle: None,
            y_sort_scale: None,
            max_save_slots: default_max_save_slots(),
            persistence_encryption: default_persistence_encryption(),
            persistence_integrity: default_persistence_integrity(),
            persistence_secret_key_env: None,
            static_native_plugins: Vec::new(),
            native_plugins: std::collections::HashMap::new(),
        }
    }
}

impl RuntimeConfig {
    #[cfg(any(target_arch = "wasm32", test))]
    fn default_3d() -> Self {
        Self {
            engine_packages: vec![
                "acacia-core".to_string(),
                "acacia-input".to_string(),
                "acacia-render".to_string(),
                "acacia-render3d".to_string(),
                "acacia-ui".to_string(),
                "acacia-physics3d".to_string(),
                "acacia-audio".to_string(),
                "acacia-animation".to_string(),
                "acacia-camera".to_string(),
                "acacia-storage".to_string(),
            ],
            ..Self::default()
        }
    }

    fn has_package(&self, id: &str) -> bool {
        self.engine_packages.iter().any(|package| package == id)
    }

    #[cfg_attr(not(feature = "acacia-render"), allow(dead_code))]
    fn has_rendering(&self) -> bool {
        self.has_package("acacia-render")
            || self.has_package("acacia-render2d")
            || self.has_package("acacia-render3d")
            || self.has_package("acacia-ui")
            || self.has_package("acacia-video")
    }

    #[cfg_attr(not(feature = "internal-window"), allow(dead_code))]
    fn has_window_output(&self) -> bool {
        self.has_rendering()
    }

    #[cfg_attr(not(feature = "internal-physics"), allow(dead_code))]
    fn has_physics(&self) -> bool {
        self.has_package("acacia-physics2d") || self.has_package("acacia-physics3d")
    }

    #[cfg_attr(not(feature = "internal-particles"), allow(dead_code))]
    fn has_particles(&self) -> bool {
        self.has_package("acacia-particles2d") || self.has_package("acacia-particles3d")
    }

    /// A project is 2D-only when it opts into `acacia-render2d` and not
    /// `acacia-render3d`. Such projects skip the 3D material pipelines, which bind up to 6
    /// descriptor sets and exceed the `maxBoundDescriptorSets` minimum of 4
    /// that mobile Vulkan (and the Android emulator's SwiftShader) enforce, and
    /// render through the 2D pipeline instead.
    fn is_2d_only(&self) -> bool {
        self.has_package("acacia-render2d") && !self.has_package("acacia-render3d")
    }
}

impl RuntimeConfig {
    #[cfg(not(target_arch = "wasm32"))]
    fn load(data_dir: &std::path::Path) -> Result<Self, RuntimeError> {
        let path = data_dir.join("runtime.toml");
        if !path.exists() {
            return Ok(Self::default());
        }
        let text = std::fs::read_to_string(&path)?;
        Ok(toml::from_str(&text)?)
    }
}

fn default_max_save_slots() -> u32 {
    10
}

fn default_persistence_encryption() -> String {
    "none".to_string()
}

fn default_persistence_integrity() -> String {
    "none".to_string()
}

fn configure_persistence(app: &mut App, config: &RuntimeConfig) {
    let app_name = if config.project_name.is_empty() {
        "acacia"
    } else {
        config.project_name.as_str()
    };

    #[cfg(target_arch = "wasm32")]
    {
        let protection = config
            .persistence_encryption
            .parse::<acacia_asset::persistence::PersistenceEncryption>()
            .and_then(|encryption| {
                config
                    .persistence_integrity
                    .parse::<acacia_asset::persistence::PersistenceIntegrity>()
                    .map(|integrity| (encryption, integrity))
            });
        match protection {
            Ok((
                acacia_asset::persistence::PersistenceEncryption::None,
                acacia_asset::persistence::PersistenceIntegrity::None,
            )) => {
                app.world
                    .insert_resource(acacia_asset::PersistenceManager::browser(
                        app_name,
                        config.max_save_slots,
                    ));
            }
            Ok(_) => {
                tracing::warn!(
                    "browser persistence protection is not supported; persistence backend disabled"
                );
            }
            Err(err) => tracing::warn!("failed to configure browser persistence: {err}"),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    let manager = match persistence_protection_from_config(config) {
        Ok(Some(protection)) => acacia_asset::PersistenceManager::desktop_with_protection(
            app_name,
            config.max_save_slots,
            protection,
        ),
        Ok(None) => acacia_asset::PersistenceManager::desktop(app_name, config.max_save_slots),
        Err(err) => {
            tracing::warn!("failed to configure persistence protection: {err}");
            return;
        }
    };

    #[cfg(not(target_arch = "wasm32"))]
    match manager {
        Ok(manager) => app.world.insert_resource(manager),
        Err(err) => tracing::warn!("failed to configure persistence backend: {err}"),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn persistence_protection_from_config(
    config: &RuntimeConfig,
) -> Result<Option<acacia_asset::persistence::PersistenceProtection>, acacia_asset::PersistenceError>
{
    let encryption = config
        .persistence_encryption
        .parse::<acacia_asset::persistence::PersistenceEncryption>()?;
    let integrity = config
        .persistence_integrity
        .parse::<acacia_asset::persistence::PersistenceIntegrity>()?;
    if encryption == acacia_asset::persistence::PersistenceEncryption::None
        && integrity == acacia_asset::persistence::PersistenceIntegrity::None
    {
        return Ok(None);
    }

    acacia_asset::persistence::PersistenceProtection::from_env(
        encryption,
        integrity,
        config.persistence_secret_key_env.as_deref(),
    )
    .map(Some)
}

#[derive(Debug, thiserror::Error)]
enum RuntimeError {
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Toml(#[from] toml::de::Error),
    #[error("{0}")]
    Asset(#[from] acacia_loader::AssetError),
    #[error("{0}")]
    Node(#[from] acacia_node::NodeError),
    #[cfg(target_arch = "wasm32")]
    #[error("{0}")]
    Web(String),
    #[cfg(target_arch = "wasm32")]
    #[error("{0}")]
    Utf8(#[from] std::string::FromUtf8Error),
    #[cfg(target_arch = "wasm32")]
    #[error("{0}")]
    Gpu(#[from] acacia_gpu::GpuError),
    #[cfg(target_arch = "wasm32")]
    #[error("{0}")]
    Winit(#[from] acacia_winit::WinitError),
}

#[cfg(not(target_arch = "wasm32"))]
struct ManagedNativeRuntimeResource {
    _runtime: acacia_scripting::hosting::nativeaot::NativeAotRuntime,
}

#[cfg(not(target_arch = "wasm32"))]
impl acacia_ecs::Resource for ManagedNativeRuntimeResource {}

#[cfg(not(target_arch = "wasm32"))]
struct ManagedCoreClrRuntimeResource {
    host: &'static acacia_scripting::hosting::bridge::CoreClrHost,
    engine_dll: std::path::PathBuf,
}

#[cfg(not(target_arch = "wasm32"))]
impl acacia_ecs::Resource for ManagedCoreClrRuntimeResource {}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone)]
struct SharedCoreClrHostState {
    host: &'static acacia_scripting::hosting::bridge::CoreClrHost,
    engine_dll: Option<std::path::PathBuf>,
}

#[cfg(not(target_arch = "wasm32"))]
static SHARED_CORECLR_HOST: std::sync::Mutex<Option<SharedCoreClrHostState>> =
    std::sync::Mutex::new(None);

#[cfg(not(target_arch = "wasm32"))]
pub fn shared_coreclr_host(
    runtime_config: &std::path::Path,
) -> Result<
    &'static acacia_scripting::hosting::bridge::CoreClrHost,
    acacia_scripting::hosting::runtime::ScriptingError,
> {
    let mut state = SHARED_CORECLR_HOST.lock().map_err(|_| {
        acacia_scripting::hosting::runtime::ScriptingError::ManagedLoadFailed(
            "CoreCLR host slot is poisoned".to_string(),
        )
    })?;
    if let Some(state) = state.as_ref() {
        return Ok(state.host);
    }

    let initialized = acacia_scripting::hosting::bridge::CoreClrHost::init(runtime_config)?;
    let initialized = Box::leak(Box::new(initialized));
    *state = Some(SharedCoreClrHostState {
        host: initialized,
        engine_dll: coreclr_owner_engine_dll(runtime_config),
    });
    Ok(initialized)
}

#[cfg(not(target_arch = "wasm32"))]
pub fn shared_coreclr_engine_bridge_dll(
    requested_engine_dll: &std::path::Path,
) -> Result<std::path::PathBuf, acacia_scripting::hosting::runtime::ScriptingError> {
    let state = SHARED_CORECLR_HOST.lock().map_err(|_| {
        acacia_scripting::hosting::runtime::ScriptingError::ManagedLoadFailed(
            "CoreCLR host slot is poisoned".to_string(),
        )
    })?;
    let owner_engine_dll = state.as_ref().and_then(|state| state.engine_dll.as_deref());
    resolve_engine_bridge_dll(owner_engine_dll, requested_engine_dll)
}

#[cfg(not(target_arch = "wasm32"))]
fn coreclr_owner_engine_dll(runtime_config: &std::path::Path) -> Option<std::path::PathBuf> {
    runtime_config
        .parent()
        .map(|dir| dir.join("Acacia.Engine.dll"))
        .filter(|path| path.is_file())
}

#[cfg(not(target_arch = "wasm32"))]
fn resolve_engine_bridge_dll(
    owner_engine_dll: Option<&std::path::Path>,
    requested_engine_dll: &std::path::Path,
) -> Result<std::path::PathBuf, acacia_scripting::hosting::runtime::ScriptingError> {
    match owner_engine_dll {
        Some(path) if path.is_file() => Ok(path.to_path_buf()),
        Some(path) => Err(
            acacia_scripting::hosting::runtime::ScriptingError::AssemblyNotFound(
                path.display().to_string(),
            ),
        ),
        None => Ok(requested_engine_dll.to_path_buf()),
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ManagedPlayScriptReloadMode {
    Patch,
    Full,
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ManagedPlayScriptReloadReport {
    pub mode: ManagedPlayScriptReloadMode,
    pub patch_requested_without_deltas: bool,
    pub detached_scripts: usize,
    pub reattached_scripts: usize,
}

#[cfg(not(target_arch = "wasm32"))]
fn discover_data_dir() -> Option<std::path::PathBuf> {
    if let Some(path) = std::env::var_os("ACACIA_DATA_DIR").map(std::path::PathBuf::from) {
        if path.exists() {
            return Some(path);
        }
    }

    let exe = std::env::current_exe().ok();
    let cwd = std::env::current_dir().ok();
    data_dir_candidates(exe.as_deref(), cwd.as_deref())
        .into_iter()
        .find(|path| path.exists())
}

/// Build the ordered list of locations to probe for the asset `data` dir,
/// given the executable path and current working directory.
///
/// Split out from [`discover_data_dir`] so the platform-specific layouts can be
/// unit-tested without depending on the real process environment.
#[cfg(any(not(target_arch = "wasm32"), test))]
fn data_dir_candidates(
    exe: Option<&std::path::Path>,
    cwd: Option<&std::path::Path>,
) -> Vec<std::path::PathBuf> {
    let mut candidates = Vec::new();
    if let Some(parent) = exe.and_then(std::path::Path::parent) {
        // Desktop / dev layout and iOS app bundle: assets sit beside the
        // executable. On iOS the bundle is flat — the executable and `data`
        // both live at the `<App>.app` root.
        candidates.push(parent.join("data"));
        if let Some(contents) = parent.parent() {
            // macOS `.app`: `<App>.app/Contents/MacOS/<exe>` → sibling Resources.
            candidates.push(contents.join("Resources/data"));
        }
    }
    if let Some(cwd) = cwd {
        candidates.push(cwd.join("data"));
    }
    candidates
}

#[cfg(not(target_arch = "wasm32"))]
fn mount_asset_data(app: &mut App, data_dir: &std::path::Path) {
    let result = (|| -> Result<(), RuntimeError> {
        let server = app.world.resource_mut::<acacia_loader::AssetServer>();
        let catalog_path = data_dir.join("catalog.bin");
        if catalog_path.exists() {
            let bytes = std::fs::read(&catalog_path)?;
            let catalog = acacia_loader::BinaryCatalog::from_bytes(&bytes)?;
            server.add_catalog(catalog);
        }
        server.add_provider(acacia_loader::LocalProvider::new(data_dir));
        Ok(())
    })();

    if let Err(err) = result {
        tracing::warn!("failed to mount runtime asset data: {err}");
    }
}

#[cfg(target_arch = "wasm32")]
fn mount_asset_data_web(
    app: &mut App,
    catalog: acacia_loader::BinaryCatalog,
    provider: acacia_loader::PackedMemoryProvider,
) {
    let server = app.world.resource_mut::<acacia_loader::AssetServer>();
    server.add_catalog(catalog);
    if !provider.is_empty() {
        server.add_provider(provider);
    }
}

#[cfg(target_arch = "wasm32")]
fn apply_project_name(app: &mut App, config: &RuntimeConfig) {
    if config.project_name.is_empty() {
        return;
    }
    tracing::info!("starting Acacia project '{}'", config.project_name);
    if let Some(window) = app.world.get_resource_mut::<acacia_window::WindowState>() {
        window.title = config.project_name.clone();
    }
}

#[cfg(target_arch = "wasm32")]
async fn build_web_app(
    config: RuntimeConfig,
    catalog: acacia_loader::BinaryCatalog,
    provider: acacia_loader::PackedMemoryProvider,
    settings: Vec<(String, toml::Table)>,
    field_map: Option<Vec<u8>>,
    startup_node: Option<(String, Vec<u8>)>,
    canvas: &web_sys::HtmlCanvasElement,
) -> Result<(App, acacia_gpu::surface::Surface<'static>), RuntimeError> {
    retain_managed_pinvoke_exports();
    let (gpu, primary_surface) = acacia_gpu::GpuDevice::new_async_with_html_canvas(
        canvas.clone(),
        canvas.width().max(1),
        canvas.height().max(1),
    )
    .await?;
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    let web_2d_only = config.is_2d_only();
    if web_2d_only {
        add_platform_plugins_before_render_core(&mut app, &config);
        app.add_plugin(acacia_render::RenderCorePlugin);
    } else {
        add_platform_plugins_before_gpu(&mut app, &config);
    }
    acacia_gpu::GpuPlugin::insert_device(&mut app, gpu);
    if web_2d_only {
        add_2d_render_pipeline(&mut app);
    } else {
        add_platform_plugins_after_gpu(&mut app, &config);
    }
    apply_runtime_config(&mut app, &config);
    if web_2d_only {
        add_2d_tail_plugins(&mut app, &config);
    }
    apply_project_name(&mut app, &config);
    configure_persistence(&mut app, &config);
    mount_asset_data_web(&mut app, catalog, provider);
    acacia_app::settings::load_settings_tables(&mut app.world, settings);

    if let Some(field_map) = field_map {
        install_web_field_map(&mut app, &field_map)?;
    }
    if init_web_managed_scripts(&mut app)? {
        acacia_scripting::ffi::data_asset::pre_cache_acaciadata(&mut app.world, None);
    }

    if let Some((path, bytes)) = startup_node {
        load_startup_node_bytes(&mut app, &path, &bytes)?;
        tracing::info!("loaded startup node {path}");
    } else {
        tracing::info!("no startup node configured; starting default world");
    }

    attach_pending_managed_scripts(&mut app.world);
    // Node assets spawned at runtime (`World.Spawn` from a script) carry the
    // same `PendingScriptFields` the boot pass above drains; drain again at end
    // of frame via `PostRender` so their authored scripts attach too.
    app.add_exclusive_system(
        acacia_ecs::Phase::PostRender,
        attach_pending_managed_scripts,
    );
    ensure_visible_world(&mut app);
    Ok((app, primary_surface))
}

#[cfg(target_arch = "wasm32")]
async fn load_web_boot_data(
    data_base_url: &str,
    scripts_base_url: &str,
) -> Result<
    (
        RuntimeConfig,
        acacia_loader::BinaryCatalog,
        acacia_loader::PackedMemoryProvider,
        Vec<(String, toml::Table)>,
        Option<Vec<u8>>,
        Option<(String, Vec<u8>)>,
    ),
    RuntimeError,
> {
    let runtime_url = web_data_url(data_base_url, "runtime.toml")?;
    let config_text = fetch_text(&runtime_url).await?;
    let config: RuntimeConfig = toml::from_str(&config_text)?;

    let catalog_url = web_data_url(data_base_url, "catalog.bin")?;
    let catalog_bytes = fetch_bytes(&catalog_url).await?;
    let catalog = acacia_loader::BinaryCatalog::from_bytes(&catalog_bytes)?;

    let mut provider = acacia_loader::PackedMemoryProvider::new();
    for group in catalog_groups(&catalog)? {
        let url = web_data_url(data_base_url, &group.file)?;
        let bytes = fetch_bytes(&url).await?;
        provider.insert_group(group.file, bytes);
    }

    let mut settings = Vec::new();
    for path in &config.project_settings {
        let key = project_setting_key(path)?;
        let url = web_data_url(data_base_url, path)?;
        let text = fetch_text(&url).await?;
        let table = text.parse::<toml::Table>()?;
        settings.push((key, table));
    }

    let startup_node = match config.startup_node_bin.as_deref() {
        Some(path) => {
            let url = web_data_url(data_base_url, path)?;
            Some((path.to_string(), fetch_bytes(&url).await?))
        }
        None => None,
    };

    let field_map_url = web_data_url(scripts_base_url, "field_map.bin")?;
    let field_map = fetch_optional_bytes(&field_map_url).await?;

    Ok((config, catalog, provider, settings, field_map, startup_node))
}

#[cfg(target_arch = "wasm32")]
fn catalog_groups(
    catalog: &acacia_loader::BinaryCatalog,
) -> Result<Vec<acacia_loader::GroupDescriptor>, RuntimeError> {
    use acacia_loader::Catalog;

    let mut ids = std::collections::HashSet::new();
    let mut groups = Vec::new();
    for entry in catalog.all_entries() {
        if !ids.insert(entry.content_group) {
            continue;
        }
        let group = catalog
            .group_descriptor(entry.content_group)
            .ok_or_else(|| {
                RuntimeError::Web(format!(
                    "catalog entry {} references missing group {:?}",
                    entry.asset_id, entry.content_group
                ))
            })?;
        groups.push(group.clone());
    }
    groups.sort_by(|a, b| a.file.cmp(&b.file));
    Ok(groups)
}

#[cfg(target_arch = "wasm32")]
fn project_setting_key(path: &str) -> Result<String, RuntimeError> {
    validate_web_data_path(path)?;
    let file_name = std::path::Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| RuntimeError::Web(format!("invalid project settings path '{path}'")))?;
    let key = file_name.strip_suffix(".acaciadata").ok_or_else(|| {
        RuntimeError::Web(format!("project settings path '{path}' is not .acaciadata"))
    })?;
    if key.is_empty() {
        return Err(RuntimeError::Web(format!(
            "project settings path '{path}' has an empty key"
        )));
    }
    Ok(key.to_string())
}

#[cfg(target_arch = "wasm32")]
fn web_data_url(base: &str, path: &str) -> Result<String, RuntimeError> {
    validate_web_data_path(path)?;
    let trimmed = base.trim();
    if trimmed.is_empty() {
        return Err(RuntimeError::Web("web data base URL is empty".to_string()));
    }
    if trimmed.ends_with('/') {
        Ok(format!("{trimmed}{path}"))
    } else {
        Ok(format!("{trimmed}/{path}"))
    }
}

#[cfg(target_arch = "wasm32")]
fn validate_web_data_path(path: &str) -> Result<(), RuntimeError> {
    if path.is_empty() {
        return Err(RuntimeError::Web("web data path is empty".to_string()));
    }
    let rel = std::path::Path::new(path);
    if rel.is_absolute() {
        return Err(RuntimeError::Web(format!(
            "web data path '{path}' must be relative"
        )));
    }
    for component in rel.components() {
        if !matches!(component, std::path::Component::Normal(_)) {
            return Err(RuntimeError::Web(format!(
                "web data path '{path}' must not contain traversal components"
            )));
        }
    }
    Ok(())
}

#[cfg(target_arch = "wasm32")]
async fn fetch_text(url: &str) -> Result<String, RuntimeError> {
    String::from_utf8(fetch_bytes(url).await?).map_err(RuntimeError::from)
}

#[cfg(target_arch = "wasm32")]
async fn fetch_optional_bytes(url: &str) -> Result<Option<Vec<u8>>, RuntimeError> {
    use wasm_bindgen::JsCast;
    use wasm_bindgen_futures::JsFuture;

    let window = web_sys::window()
        .ok_or_else(|| RuntimeError::Web("browser window is unavailable".to_string()))?;
    let response_value = JsFuture::from(window.fetch_with_str(url))
        .await
        .map_err(js_error)?;
    let response: web_sys::Response = response_value
        .dyn_into()
        .map_err(|err| RuntimeError::Web(format!("fetch {url} returned {err:?}")))?;
    if response.status() == 404 {
        return Ok(None);
    }
    if !response.ok() {
        return Err(RuntimeError::Web(format!(
            "fetch {url} failed with HTTP {}",
            response.status()
        )));
    }
    let buffer = JsFuture::from(
        response
            .array_buffer()
            .map_err(|err| RuntimeError::Web(format!("failed to read {url}: {err:?}")))?,
    )
    .await
    .map_err(js_error)?;
    let bytes = js_sys::Uint8Array::new(&buffer);
    let mut out = vec![0u8; bytes.length() as usize];
    bytes.copy_to(&mut out);
    Ok(Some(out))
}

#[cfg(target_arch = "wasm32")]
async fn fetch_bytes(url: &str) -> Result<Vec<u8>, RuntimeError> {
    use wasm_bindgen::JsCast;
    use wasm_bindgen_futures::JsFuture;

    let window = web_sys::window()
        .ok_or_else(|| RuntimeError::Web("browser window is unavailable".to_string()))?;
    let response_value = JsFuture::from(window.fetch_with_str(url))
        .await
        .map_err(js_error)?;
    let response: web_sys::Response = response_value
        .dyn_into()
        .map_err(|err| RuntimeError::Web(format!("fetch {url} returned {err:?}")))?;
    if !response.ok() {
        return Err(RuntimeError::Web(format!(
            "fetch {url} failed with HTTP {}",
            response.status()
        )));
    }
    let buffer = JsFuture::from(
        response
            .array_buffer()
            .map_err(|err| RuntimeError::Web(format!("failed to read {url}: {err:?}")))?,
    )
    .await
    .map_err(js_error)?;
    let bytes = js_sys::Uint8Array::new(&buffer);
    let mut out = vec![0u8; bytes.length() as usize];
    bytes.copy_to(&mut out);
    Ok(out)
}

#[cfg(target_arch = "wasm32")]
fn canvas_by_id(id: &str) -> Result<web_sys::HtmlCanvasElement, RuntimeError> {
    use wasm_bindgen::JsCast;

    if id.trim().is_empty() {
        return Err(RuntimeError::Web("canvas id is empty".to_string()));
    }
    let window = web_sys::window()
        .ok_or_else(|| RuntimeError::Web("browser window is unavailable".to_string()))?;
    let document = window
        .document()
        .ok_or_else(|| RuntimeError::Web("browser document is unavailable".to_string()))?;
    let element = document
        .get_element_by_id(id)
        .ok_or_else(|| RuntimeError::Web(format!("canvas element '{id}' was not found")))?;
    element
        .dyn_into::<web_sys::HtmlCanvasElement>()
        .map_err(|_| RuntimeError::Web(format!("element '{id}' is not a canvas")))
}

#[cfg(target_arch = "wasm32")]
fn js_error(value: wasm_bindgen::JsValue) -> RuntimeError {
    RuntimeError::Web(format!("{value:?}"))
}

#[cfg(target_arch = "wasm32")]
fn runtime_error_to_js(err: RuntimeError) -> wasm_bindgen::JsValue {
    wasm_bindgen::JsValue::from_str(&err.to_string())
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedHasScripts)]
    fn js_managed_has_scripts() -> bool;

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedInit)]
    fn js_managed_init() -> i32;

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedOnAwake)]
    fn js_managed_on_awake(gc_handle: u64, entity_bits: u64);

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedBeginScriptFrame)]
    fn js_managed_begin_script_frame();

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedEndScriptFrame)]
    fn js_managed_end_script_frame();

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedOnEnable)]
    fn js_managed_on_enable(gc_handle: u64, entity_bits: u64);

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedOnDisable)]
    fn js_managed_on_disable(gc_handle: u64, entity_bits: u64);

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedOnStart)]
    fn js_managed_on_start(gc_handle: u64, entity_bits: u64);

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedOnUpdate)]
    fn js_managed_on_update(gc_handle: u64, entity_bits: u64, delta_time: f32);

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedOnFixedUpdate)]
    fn js_managed_on_fixed_update(gc_handle: u64, entity_bits: u64, fixed_delta_time: f32);

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedOnLateUpdate)]
    fn js_managed_on_late_update(gc_handle: u64, entity_bits: u64, delta_time: f32);

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedOnDestroy)]
    fn js_managed_on_destroy(gc_handle: u64, entity_bits: u64);

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedOnCollision)]
    fn js_managed_on_collision(
        gc_handle: u64,
        entity_bits: u64,
        other_entity_bits: u64,
        kind: u8,
        contacts_ptr: u32,
        contacts_len: i32,
        total_impulse: f32,
    );

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedOnTrigger)]
    fn js_managed_on_trigger(gc_handle: u64, entity_bits: u64, other_entity_bits: u64, kind: u8);

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedSyncFromEcs)]
    fn js_managed_sync_from_ecs(gc_handle: u64, blob_ptr: u32, blob_size: u32);

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedSyncToEcs)]
    fn js_managed_sync_to_ecs(gc_handle: u64, blob_ptr: u32, blob_size: u32);

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedSwapEvents)]
    fn js_managed_swap_events();

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedPlayEnter)]
    fn js_managed_play_enter(buf_ptr: u32, buf_len: i32, out_buf_ptr: u32, out_buf_len: u32)
        -> i32;

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedPlayExit)]
    fn js_managed_play_exit();

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedPlayFree)]
    fn js_managed_play_free(ptr: u32);

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedDataLoad)]
    fn js_managed_data_load(
        asset_id_ptr: u32,
        asset_id_len: i32,
        type_id: u64,
        toml_ptr: u32,
        toml_len: i32,
    ) -> i32;

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedDataEvict)]
    fn js_managed_data_evict(asset_id_ptr: u32, asset_id_len: i32) -> i32;

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedDataReload)]
    fn js_managed_data_reload(
        asset_id_ptr: u32,
        asset_id_len: i32,
        toml_ptr: u32,
        toml_len: i32,
    ) -> i32;
}

#[cfg(target_arch = "wasm32")]
fn install_web_field_map(app: &mut App, data: &[u8]) -> Result<(), RuntimeError> {
    let entries = acacia_scripting::field_map::parse_field_map(data).map_err(|err| {
        RuntimeError::Web(format!("failed to parse scripts/field_map.bin: {err}"))
    })?;
    app.world
        .insert_resource(acacia_scripting::field_map::FieldMapResource::from_entries(
            entries,
        ));
    Ok(())
}

#[cfg(target_arch = "wasm32")]
fn init_web_managed_scripts(app: &mut App) -> Result<bool, RuntimeError> {
    if !js_managed_has_scripts() {
        return Ok(false);
    }

    let Some(_world_guard) =
        acacia_scripting::ffi::world_ptr::enter_world_ptr(&mut app.world as *mut acacia_ecs::World)
    else {
        return Err(RuntimeError::Web(
            "failed to enter world pointer while initializing browser managed scripts".to_string(),
        ));
    };

    let status = js_managed_init();
    if status != 0 {
        return Err(RuntimeError::Web(format!(
            "browser managed script bootstrap failed with status {status}"
        )));
    }

    app.world
        .insert_resource(acacia_scripting::dispatch::ScriptDispatcher {
            on_start: Some(web_managed_on_start),
            on_update: Some(web_managed_on_update),
            on_fixed_update: Some(web_managed_on_fixed_update),
            on_late_update: Some(web_managed_on_late_update),
            on_destroy: Some(web_managed_on_destroy),
            on_awake: Some(web_managed_on_awake),
            begin_script_frame: Some(web_managed_begin_script_frame),
            end_script_frame: Some(web_managed_end_script_frame),
            on_enable: Some(web_managed_on_enable),
            on_disable: Some(web_managed_on_disable),
            on_collision: Some(web_managed_on_collision),
            on_trigger: Some(web_managed_on_trigger),
            on_sync_from_ecs: Some(web_managed_sync_from_ecs),
            on_sync_to_ecs: Some(web_managed_sync_to_ecs),
            swap_events: Some(web_managed_swap_events),
        });
    app.world
        .insert_resource(acacia_scripting::data_dispatch::DataDispatcher {
            load: Some(web_managed_data_load),
            evict: Some(web_managed_data_evict),
            reload: Some(web_managed_data_reload),
        });
    app.world
        .insert_resource(acacia_scripting::dispatch::ManagedPlayDispatcher {
            enter: web_managed_play_enter,
            exit: Some(web_managed_play_exit),
            free: web_managed_play_free,
            // The browser managed host has no additive renderer-merge entry; the
            // authored renderer asset is applied only on the native boot path.
            apply_project_renderer: None,
        });
    Ok(true)
}

#[cfg(target_arch = "wasm32")]
unsafe extern "C" fn web_managed_on_awake(gc_handle: u64, entity_bits: u64) {
    js_managed_on_awake(gc_handle, entity_bits);
}

#[cfg(target_arch = "wasm32")]
unsafe extern "C" fn web_managed_begin_script_frame() {
    js_managed_begin_script_frame();
}

#[cfg(target_arch = "wasm32")]
unsafe extern "C" fn web_managed_end_script_frame() {
    js_managed_end_script_frame();
}

#[cfg(target_arch = "wasm32")]
unsafe extern "C" fn web_managed_on_enable(gc_handle: u64, entity_bits: u64) {
    js_managed_on_enable(gc_handle, entity_bits);
}

#[cfg(target_arch = "wasm32")]
unsafe extern "C" fn web_managed_on_disable(gc_handle: u64, entity_bits: u64) {
    js_managed_on_disable(gc_handle, entity_bits);
}

#[cfg(target_arch = "wasm32")]
unsafe extern "C" fn web_managed_on_start(gc_handle: u64, entity_bits: u64) {
    js_managed_on_start(gc_handle, entity_bits);
}

#[cfg(target_arch = "wasm32")]
unsafe extern "C" fn web_managed_on_update(gc_handle: u64, entity_bits: u64, delta_time: f32) {
    js_managed_on_update(gc_handle, entity_bits, delta_time);
}

#[cfg(target_arch = "wasm32")]
unsafe extern "C" fn web_managed_on_fixed_update(
    gc_handle: u64,
    entity_bits: u64,
    fixed_delta_time: f32,
) {
    js_managed_on_fixed_update(gc_handle, entity_bits, fixed_delta_time);
}

#[cfg(target_arch = "wasm32")]
unsafe extern "C" fn web_managed_on_late_update(gc_handle: u64, entity_bits: u64, delta_time: f32) {
    js_managed_on_late_update(gc_handle, entity_bits, delta_time);
}

#[cfg(target_arch = "wasm32")]
unsafe extern "C" fn web_managed_on_destroy(gc_handle: u64, entity_bits: u64) {
    js_managed_on_destroy(gc_handle, entity_bits);
}

#[cfg(target_arch = "wasm32")]
unsafe extern "C" fn web_managed_on_collision(
    gc_handle: u64,
    entity_bits: u64,
    other_entity_bits: u64,
    kind: u8,
    contacts_ptr: *const u8,
    contacts_len: i32,
    total_impulse: f32,
) {
    js_managed_on_collision(
        gc_handle,
        entity_bits,
        other_entity_bits,
        kind,
        contacts_ptr as u32,
        contacts_len,
        total_impulse,
    );
}

#[cfg(target_arch = "wasm32")]
unsafe extern "C" fn web_managed_on_trigger(
    gc_handle: u64,
    entity_bits: u64,
    other_entity_bits: u64,
    kind: u8,
) {
    js_managed_on_trigger(gc_handle, entity_bits, other_entity_bits, kind);
}

#[cfg(target_arch = "wasm32")]
unsafe extern "C" fn web_managed_sync_from_ecs(
    gc_handle: u64,
    blob_ptr: *const u8,
    blob_size: u32,
) {
    js_managed_sync_from_ecs(gc_handle, blob_ptr as u32, blob_size);
}

#[cfg(target_arch = "wasm32")]
unsafe extern "C" fn web_managed_sync_to_ecs(gc_handle: u64, blob_ptr: *mut u8, blob_size: u32) {
    js_managed_sync_to_ecs(gc_handle, blob_ptr as u32, blob_size);
}

#[cfg(target_arch = "wasm32")]
unsafe extern "C" fn web_managed_swap_events() {
    js_managed_swap_events();
}

#[cfg(target_arch = "wasm32")]
unsafe extern "C" fn web_managed_play_enter(
    buf_ptr: *const u8,
    buf_len: i32,
    out_buf_ptr: *mut *mut u8,
    out_buf_len: *mut i32,
) -> i32 {
    js_managed_play_enter(
        buf_ptr as u32,
        buf_len,
        out_buf_ptr as u32,
        out_buf_len as u32,
    )
}

#[cfg(target_arch = "wasm32")]
unsafe extern "C" fn web_managed_play_exit() {
    js_managed_play_exit();
}

#[cfg(target_arch = "wasm32")]
unsafe extern "C" fn web_managed_play_free(ptr: *mut u8) {
    js_managed_play_free(ptr as u32);
}

#[cfg(target_arch = "wasm32")]
unsafe extern "C" fn web_managed_data_load(
    asset_id_ptr: *const u8,
    asset_id_len: i32,
    type_id: u64,
    toml_ptr: *const u8,
    toml_len: i32,
) -> i32 {
    js_managed_data_load(
        asset_id_ptr as u32,
        asset_id_len,
        type_id,
        toml_ptr as u32,
        toml_len,
    )
}

#[cfg(target_arch = "wasm32")]
unsafe extern "C" fn web_managed_data_evict(asset_id_ptr: *const u8, asset_id_len: i32) -> i32 {
    js_managed_data_evict(asset_id_ptr as u32, asset_id_len)
}

#[cfg(target_arch = "wasm32")]
unsafe extern "C" fn web_managed_data_reload(
    asset_id_ptr: *const u8,
    asset_id_len: i32,
    toml_ptr: *const u8,
    toml_len: i32,
) -> i32 {
    js_managed_data_reload(asset_id_ptr as u32, asset_id_len, toml_ptr as u32, toml_len)
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub async fn acacia_runtime_run_web(
    canvas_id: String,
    data_base_url: String,
    scripts_base_url: String,
) -> Result<(), wasm_bindgen::JsValue> {
    init_logging();
    let result = async {
        let canvas = canvas_by_id(&canvas_id)?;
        let (config, catalog, provider, settings, field_map, startup_node) =
            load_web_boot_data(&data_base_url, &scripts_base_url).await?;
        let (app, primary_surface) = build_web_app(
            config,
            catalog,
            provider,
            settings,
            field_map,
            startup_node,
            &canvas,
        )
        .await?;
        acacia_winit::run_web(app, canvas, primary_surface)?;
        Ok::<(), RuntimeError>(())
    }
    .await;
    result.map_err(runtime_error_to_js)
}

#[cfg(not(target_arch = "wasm32"))]
fn load_managed_scripts(app: &mut App, data_dir: &std::path::Path) {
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

#[cfg(not(target_arch = "wasm32"))]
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

#[cfg(not(target_arch = "wasm32"))]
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
/// into the app binary — there is no app-private library to `dlopen` — so bind
/// directly to its exported entry points. The build only links such a binary
/// when the scripts were AOT-compiled, and the caller has already verified the
/// scripts directory exists, so the runtime is always available there.
#[cfg(all(not(target_arch = "wasm32"), not(target_os = "ios")))]
fn open_native_runtime(scripts_dir: &std::path::Path) -> Option<NativeRuntimeLoad> {
    let library = first_native_script_library(scripts_dir)?;
    let source = library.display().to_string();
    Some((
        acacia_scripting::hosting::nativeaot::NativeAotRuntime::load(&library),
        source,
    ))
}

#[cfg(all(not(target_arch = "wasm32"), target_os = "ios"))]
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
#[cfg(not(target_arch = "wasm32"))]
fn load_native_plugins(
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
#[cfg(not(target_arch = "wasm32"))]
fn register_static_native_plugins(app: &App, names: &[String]) {
    for name in names {
        app.register_static_native_plugin(name);
        tracing::info!("registered static native plugin '{name}'");
    }
}

#[cfg(not(target_arch = "wasm32"))]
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
#[cfg(not(target_arch = "wasm32"))]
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

#[cfg(not(target_arch = "wasm32"))]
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

#[cfg(not(target_arch = "wasm32"))]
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

#[cfg(not(target_arch = "wasm32"))]
fn clear_serialized_reload_snapshot(
    callbacks: &acacia_scripting::hosting::reload::ReloadCallbacks,
) {
    unsafe {
        (callbacks.deserialize_all)(std::ptr::null(), 0);
    }
}

#[cfg(not(target_arch = "wasm32"))]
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
#[cfg(all(not(target_arch = "wasm32"), target_os = "android"))]
const ANDROID_MANAGED_SONAME: &str = "libacacia_managed_scripts.so";

// iOS statically links its managed NativeAOT scripts into the app binary, so
// there is no library file to scan for; the static loader binds them directly.
#[cfg(all(not(target_arch = "wasm32"), not(target_os = "ios")))]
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

#[cfg(not(target_arch = "wasm32"))]
fn first_coreclr_runtime_config(scripts_dir: &std::path::Path) -> Option<std::path::PathBuf> {
    let mut files = collect_files(scripts_dir).ok()?;
    files.sort();
    files.into_iter().find(|path| {
        path.file_name()
            .and_then(|value| value.to_str())
            .is_some_and(|value| value.ends_with(".runtimeconfig.json"))
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn coreclr_runtime_config_stem(path: &std::path::Path) -> Option<String> {
    path.file_name()
        .and_then(|value| value.to_str())
        .and_then(|value| value.strip_suffix(".runtimeconfig.json"))
        .map(str::to_string)
}

#[cfg(all(not(target_arch = "wasm32"), target_os = "macos"))]
fn native_script_extension() -> &'static str {
    "dylib"
}

#[cfg(all(not(target_arch = "wasm32"), target_os = "linux"))]
fn native_script_extension() -> &'static str {
    "so"
}

#[cfg(all(not(target_arch = "wasm32"), target_os = "windows"))]
fn native_script_extension() -> &'static str {
    "dll"
}

// Android resolves its managed library by soname rather than by scanning for a
// file extension (see `first_native_script_library`), so it needs no entry
// here; excluding it keeps this helper from compiling unused on that target.
#[cfg(all(
    not(target_arch = "wasm32"),
    not(any(
        target_os = "macos",
        target_os = "linux",
        target_os = "windows",
        target_os = "android",
        target_os = "ios"
    ))
))]
fn native_script_extension() -> &'static str {
    "so"
}

#[cfg(not(target_arch = "wasm32"))]
fn load_startup_node(app: &mut App, data_dir: &std::path::Path, config: &RuntimeConfig) {
    let Some(node_path) = config
        .startup_node_bin
        .as_deref()
        .map(|path| data_dir.join(path))
    else {
        tracing::info!("no startup node configured; starting default world");
        return;
    };

    if !node_path.exists() {
        tracing::warn!("startup node {} does not exist", node_path.display());
        return;
    }

    let display_path = node_path.display().to_string();
    let result = (|| -> Result<(), RuntimeError> {
        let bytes = std::fs::read(&node_path)?;
        load_startup_node_bytes(app, &display_path, &bytes)
    })();

    match result {
        Ok(()) => tracing::info!(
            "loaded startup node {}{}",
            display_path,
            config
                .startup_world
                .as_deref()
                .map(|world| format!(" from {world}"))
                .unwrap_or_default()
        ),
        Err(err) => tracing::error!("failed to load startup node {display_path}: {err}"),
    }
}

fn load_startup_node_bytes(
    app: &mut App,
    path_display: &str,
    bytes: &[u8],
) -> Result<(), RuntimeError> {
    let node_file = acacia_node::binary::read_binary(bytes)?;
    let node_id = node_file.header.id;
    if app
        .world
        .resource::<acacia_node::LoadedNodeRegistry>()
        .is_loaded(node_id)
    {
        return Err(RuntimeError::Node(acacia_node::NodeError::DuplicateNodeId(
            node_id,
        )));
    }

    let load = acacia_node::load_node_file_into_world(&mut app.world, &node_file)?;
    app.world
        .register_component::<acacia_node::LoadedNodeOwner>("LoadedNodeOwner");
    for &entity in &load.all_entities {
        app.world
            .add_component(entity, acacia_node::LoadedNodeOwner(load.node_id));
    }
    app.world
        .resource_mut::<acacia_node::LoadedNodeRegistry>()
        .register_node(acacia_node::LoadedNode {
            node_id: load.node_id,
            name: load.node_name,
            path: path_display.to_string(),
            root_entities: load.root_entities,
        });
    Ok(())
}

#[derive(Debug)]
struct PendingManagedScriptEntry {
    entity_bits: u64,
    script_name: String,
    field_toml: Vec<u8>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct ManagedScriptAttachReport {
    attempted: usize,
    attached: usize,
    failed: usize,
    attempted_names: Vec<String>,
    failed_details: Vec<String>,
}

/// Instantiate and attach managed scripts authored in node data, consuming the
/// `PendingScriptFields` the node loader stamped on spawned entities. Called
/// once at boot after `load_startup_node`, and again every frame at
/// `Phase::PostRender` so node assets spawned at runtime (`World.Spawn` from a
/// script) get their authored scripts too; Awake/Start then fire on the next
/// script dispatch. Failures are log-and-move-on: the pending fields are
/// consumed up front so a bad entry is reported once, not retried every frame.
fn attach_pending_managed_scripts(world: &mut acacia_ecs::World) {
    let _ = attach_pending_managed_scripts_report(world);
}

fn attach_pending_managed_scripts_report(
    world: &mut acacia_ecs::World,
) -> ManagedScriptAttachReport {
    let Some(play) = world
        .get_resource::<acacia_scripting::dispatch::ManagedPlayDispatcher>()
        .copied()
    else {
        return ManagedScriptAttachReport::default();
    };

    let entries = collect_pending_managed_script_entries(world);
    if entries.is_empty() {
        return ManagedScriptAttachReport::default();
    }
    let mut report = ManagedScriptAttachReport {
        attempted: entries.len(),
        attached: 0,
        failed: 0,
        attempted_names: entries
            .iter()
            .map(|entry| entry.script_name.clone())
            .collect(),
        failed_details: Vec::new(),
    };

    let buffer = encode_pending_managed_script_entries(&entries);
    if buffer.len() > i32::MAX as usize {
        tracing::error!(
            "managed script attach buffer is too large: {} bytes",
            buffer.len()
        );
        report.failed = report.attempted;
        consume_pending_script_fields(world);
        return report;
    }

    let mut out_ptr: *mut u8 = std::ptr::null_mut();
    let mut out_len: i32 = 0;
    let mut attached = 0usize;
    let mut failed = 0usize;
    {
        let Some(_world_guard) =
            acacia_scripting::ffi::world_ptr::enter_world_ptr(world as *mut acacia_ecs::World)
        else {
            tracing::error!("failed to enter world pointer while attaching managed scripts");
            unsafe { (play.free)(out_ptr) };
            report.failed = report.attempted;
            consume_pending_script_fields(world);
            return report;
        };

        let created = unsafe {
            (play.enter)(
                buffer.as_ptr(),
                buffer.len() as i32,
                &mut out_ptr,
                &mut out_len,
            )
        };
        if created < 0 {
            tracing::error!("managed play enter failed while attaching node scripts");
            if !out_ptr.is_null() {
                unsafe { (play.free)(out_ptr) };
            }
            report.failed = report.attempted;
            record_pending_script_attach_failures(
                &mut report,
                &entries,
                "managed play enter failed",
            );
            consume_pending_script_fields(world);
            return report;
        }
        if out_ptr.is_null() || out_len <= 0 {
            let names: Vec<&str> = entries
                .iter()
                .map(|entry| entry.script_name.as_str())
                .collect();
            tracing::warn!(
                "managed play enter created no scripts from {} authored entries: [{}] \
                 (each name must match a registered script's fully qualified type name)",
                entries.len(),
                names.join(", ")
            );
            if !out_ptr.is_null() {
                unsafe { (play.free)(out_ptr) };
            }
            report.failed = report.attempted;
            record_pending_script_attach_failures(
                &mut report,
                &entries,
                "managed play enter did not return an instance",
            );
            consume_pending_script_fields(world);
            return report;
        }

        let response =
            unsafe { std::slice::from_raw_parts(out_ptr as *const u8, out_len as usize) };
        let mut pending = pending_script_attach_keys(&entries);
        for chunk in response.chunks_exact(32) {
            let entity_bits = u64::from_le_bytes(chunk[0..8].try_into().unwrap());
            let type_id = u64::from_le_bytes(chunk[8..16].try_into().unwrap());
            let gc_handle = u64::from_le_bytes(chunk[16..24].try_into().unwrap());
            let script_name = take_pending_script_name(&mut pending, entity_bits, type_id)
                .unwrap_or_else(|| format!("script type {type_id:#x} on entity {entity_bits:#x}"));
            let status = unsafe {
                acacia_scripting::ffi::script::acacia_script_attach_to_world(
                    world as *mut acacia_ecs::World,
                    acacia_scripting::types::FfiEntity(entity_bits),
                    acacia_scripting::types::FfiScriptTypeId(type_id),
                    acacia_scripting::types::FfiGCHandle(gc_handle),
                )
            };
            if status == acacia_scripting::StatusCode::Ok {
                attached += 1;
            } else {
                failed += 1;
                let detail = acacia_last_error_detail();
                if detail.is_empty() {
                    report.failed_details.push(format!(
                        "{script_name} on entity {entity_bits:#x}: {status:?}"
                    ));
                } else {
                    report.failed_details.push(format!(
                        "{script_name} on entity {entity_bits:#x}: {status:?}: {detail}"
                    ));
                }
                tracing::warn!(
                    "failed to attach managed script {script_name} entity={entity_bits:#x} \
                     type={type_id:#x}: {:?}: {}",
                    status,
                    detail
                );
            }
        }
        for PendingScriptAttachKey {
            entity_bits,
            script_name,
            ..
        } in pending
        {
            failed += 1;
            report.failed_details.push(format!(
                "{script_name} on entity {entity_bits:#x}: managed play enter did not return an instance"
            ));
        }
    }
    unsafe { (play.free)(out_ptr) };
    consume_pending_script_fields(world);

    report.attached = attached;
    report.failed += failed;
    if failed == 0 {
        tracing::info!(
            "attached {attached}/{} managed scripts from node data",
            entries.len()
        );
    } else {
        tracing::warn!(
            "attached {attached}/{} managed scripts from node data ({failed} failed)",
            entries.len()
        );
    }
    report
}

/// Remove `PendingScriptFields` from every entity that carries it. The attach
/// pass runs once per frame; without this the same authored scripts would be
/// re-instantiated every frame.
fn consume_pending_script_fields(world: &mut acacia_ecs::World) {
    let type_id = acacia_core::ComponentTypeId::of::<acacia_ecs::PendingScriptFields>();
    let entities: Vec<_> = world
        .iter_component_by_id(type_id)
        .map(|(entity, _)| entity)
        .collect();
    for entity in entities {
        world.remove_component::<acacia_ecs::PendingScriptFields>(entity);
    }
}

/// Run the additive startup merge once: invoke the managed
/// `ApplyProjectRenderer` entry, which loads the project's authored renderer
/// asset and merges its features onto the plugin-assembled `RenderPipeline`.
///
/// Called once during boot, after `pre_cache_acaciadata` (so the renderer and
/// its feature assets resolve from the managed `DataBridge` cache without
/// re-entering FFI) and before the first frame. A clean no-op when the project
/// has no managed runtime (e.g. headless tests) or no callback resolved. On a
/// non-zero return the merge failed (unloadable renderer, unknown feature id,
/// rendering-path mismatch, ...); the managed side already wrote the detail to
/// stderr, and this surfaces it loudly at `error` level.
#[cfg(not(target_arch = "wasm32"))]
fn apply_project_renderer_merge(world: &mut acacia_ecs::World, config: &RuntimeConfig) {
    if config.is_2d_only() {
        tracing::info!("skipping project renderer asset merge for 2D-only runtime");
        return;
    }

    let Some(apply) = world
        .get_resource::<acacia_scripting::dispatch::ManagedPlayDispatcher>()
        .and_then(|play| play.apply_project_renderer)
    else {
        return;
    };

    let Some(_world_guard) =
        acacia_scripting::ffi::world_ptr::enter_world_ptr(world as *mut acacia_ecs::World)
    else {
        tracing::error!("failed to enter world pointer while applying the project renderer");
        return;
    };

    // Safety: `apply` was resolved from an `[UnmanagedCallersOnly]` method with
    // the `() -> i32` signature.
    let rc = unsafe { apply() };
    if rc == 0 {
        tracing::info!("applied project renderer asset (additive startup merge)");
    } else {
        tracing::error!(
            "project renderer additive merge failed (code {rc}); the authored renderer asset \
             was not applied -- see the managed error above"
        );
    }
}

fn collect_pending_managed_script_entries(
    world: &acacia_ecs::World,
) -> Vec<PendingManagedScriptEntry> {
    let type_id = acacia_core::ComponentTypeId::of::<acacia_ecs::PendingScriptFields>();
    let mut entries = Vec::new();

    for (entity, ptr) in world.iter_component_by_id(type_id) {
        let pending = unsafe { &*(ptr as *const acacia_ecs::PendingScriptFields) };
        let entity_bits = (entity.generation() as u64) << 32 | entity.index() as u64;
        for (script_name, field_toml) in &pending.scripts {
            let field_toml = normalized_pending_script_toml(script_name, field_toml);
            let Some(field_toml) = field_toml else {
                continue;
            };
            entries.push(PendingManagedScriptEntry {
                entity_bits,
                script_name: script_name.clone(),
                field_toml,
            });
        }
    }

    entries.sort_by(|a, b| {
        a.entity_bits
            .cmp(&b.entity_bits)
            .then_with(|| a.script_name.cmp(&b.script_name))
    });
    entries
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct PendingScriptAttachKey {
    entity_bits: u64,
    type_id: u64,
    script_name: String,
}

fn pending_script_attach_keys(
    entries: &[PendingManagedScriptEntry],
) -> Vec<PendingScriptAttachKey> {
    entries
        .iter()
        .map(|entry| PendingScriptAttachKey {
            entity_bits: entry.entity_bits,
            type_id: script_type_id_from_name(&entry.script_name),
            script_name: entry.script_name.clone(),
        })
        .collect()
}

fn record_pending_script_attach_failures(
    report: &mut ManagedScriptAttachReport,
    entries: &[PendingManagedScriptEntry],
    reason: &str,
) {
    report.failed_details.extend(entries.iter().map(|entry| {
        format!(
            "{} on entity {:#x}: {reason}",
            entry.script_name, entry.entity_bits
        )
    }));
}

fn take_pending_script_name(
    pending: &mut Vec<PendingScriptAttachKey>,
    entity_bits: u64,
    type_id: u64,
) -> Option<String> {
    let index = pending
        .iter()
        .position(|entry| entry.entity_bits == entity_bits && entry.type_id == type_id)?;
    Some(pending.swap_remove(index).script_name)
}

fn script_type_id_from_name(name: &str) -> u64 {
    xxhash_rust::xxh64::xxh64(name.as_bytes(), 0)
}

fn acacia_last_error_detail() -> String {
    let mut buffer = vec![0u8; 1024];
    let len = unsafe {
        acacia_scripting::acacia_get_last_error(buffer.as_mut_ptr(), buffer.len() as i32)
    };
    if len <= 1 {
        return String::new();
    }
    let len = (len as usize).saturating_sub(1).min(buffer.len());
    String::from_utf8_lossy(&buffer[..len]).into_owned()
}

fn normalized_pending_script_toml(script_name: &str, field_toml: &[u8]) -> Option<Vec<u8>> {
    let Ok(toml_text) = std::str::from_utf8(field_toml) else {
        return Some(field_toml.to_vec());
    };
    let Ok(mut fields) = toml_text.parse::<toml::Table>() else {
        return Some(field_toml.to_vec());
    };
    if !acacia_node::script_table_enabled(&fields) {
        tracing::info!("skipping disabled managed script {script_name}");
        return None;
    }
    fields.remove(acacia_node::SCRIPT_METADATA_TABLE);
    match toml::to_string(&fields) {
        Ok(text) => Some(text.into_bytes()),
        Err(err) => {
            tracing::warn!("failed to normalize script fields for {script_name}: {err}");
            Some(field_toml.to_vec())
        }
    }
}

fn encode_pending_managed_script_entries(entries: &[PendingManagedScriptEntry]) -> Vec<u8> {
    let mut buffer = Vec::new();
    for entry in entries {
        let name_bytes = entry.script_name.as_bytes();
        if name_bytes.len() > u16::MAX as usize {
            tracing::warn!(
                "skipping managed script with overlong type name: {}",
                entry.script_name
            );
            continue;
        }
        if entry.field_toml.len() > u32::MAX as usize {
            tracing::warn!(
                "skipping managed script {} because field data is too large",
                entry.script_name
            );
            continue;
        }

        buffer.extend_from_slice(&entry.entity_bits.to_le_bytes());
        buffer.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        buffer.extend_from_slice(name_bytes);
        buffer.extend_from_slice(&(entry.field_toml.len() as u32).to_le_bytes());
        buffer.extend_from_slice(&entry.field_toml);
    }
    buffer
}

fn ensure_visible_world(app: &mut App) {
    #[cfg(not(feature = "acacia-render3d"))]
    let _ = app;

    #[cfg(feature = "acacia-render3d")]
    {
        let has_camera = app.world.all_entities().any(|entity| {
            app.world
                .get_component::<acacia_render::Camera3D>(entity)
                .is_some()
        });
        let has_mesh = app.world.all_entities().any(|entity| {
            app.world
                .get_component::<acacia_render::MeshRenderer>(entity)
                .is_some()
        });
        #[cfg(feature = "acacia-ui")]
        let has_ui = app.world.all_entities().any(|entity| {
            app.world
                .get_component::<acacia_ui::UICanvas>(entity)
                .is_some()
        });
        #[cfg(not(feature = "acacia-ui"))]
        let has_ui = false;
        #[cfg(feature = "acacia-render2d")]
        let has_camera_2d = app.world.all_entities().any(|entity| {
            app.world
                .get_component::<acacia_render2d::Camera2D>(entity)
                .is_some()
        });
        #[cfg(not(feature = "acacia-render2d"))]
        let has_camera_2d = false;
        #[cfg(feature = "acacia-render2d")]
        let has_sprite = app.world.all_entities().any(|entity| {
            app.world
                .get_component::<acacia_render2d::SpriteRenderer2D>(entity)
                .is_some()
        });
        #[cfg(not(feature = "acacia-render2d"))]
        let has_sprite = false;
        #[cfg(feature = "acacia-render2d")]
        let has_tilemap = app.world.all_entities().any(|entity| {
            app.world
                .get_component::<acacia_tilemap::Tilemap>(entity)
                .is_some()
        });
        #[cfg(not(feature = "acacia-render2d"))]
        let has_tilemap = false;

        // 2D worlds own their own camera + renderer set (`Camera2D` +
        // `SpriteRenderer2D`/`Tilemap`). Don't spawn the 3D default camera or
        // cube over them; that would composite a placeholder over 2D output.
        let world_has_2d = has_camera_2d || has_sprite || has_tilemap;

        if !has_camera && !world_has_2d {
            spawn_default_camera(app);
        }
        if !has_mesh && !has_ui && !world_has_2d {
            spawn_default_cube(app);
        }
    }
}

#[cfg(feature = "acacia-render3d")]
fn spawn_default_camera(app: &mut App) {
    let entity = acacia_node::create_node(&mut app.world, acacia_node::NodeDimension::D3);
    let transform = acacia_ecs::GlobalTransform3D {
        position: glam::Vec3::new(0.0, 0.0, 4.0),
        rotation: glam::Quat::IDENTITY,
        scale: glam::Vec3::ONE,
    };
    app.world.add_component(
        entity,
        acacia_ecs::LocalTransform3D {
            position: transform.position,
            rotation: transform.rotation,
            scale: transform.scale,
        },
    );
    app.world.add_component(entity, transform);
    let mut camera = acacia_render::Camera3D::default();
    camera.clear_mode = acacia_render::CameraClearMode::SolidColor;
    camera.clear_color = [0.035, 0.04, 0.055, 1.0];
    app.world.add_component(entity, camera);
}

#[cfg(feature = "acacia-render3d")]
fn spawn_default_cube(app: &mut App) {
    let mesh_id = acacia_core::AssetId::from_uuid(uuid::Uuid::from_u128(
        0xacac_1a00_0000_0000_0000_000000000001,
    ));
    let material_id = acacia_render::MaterialId(acacia_core::AssetId::from_uuid(
        uuid::Uuid::from_u128(0xacac_1a00_0000_0000_0000_000000000002),
    ));

    let mesh = acacia_loader::Handle::<acacia_mesh::Mesh>::new(mesh_id);
    mesh.set_loading();
    mesh.set_loaded(acacia_mesh::cube_mesh());

    if let Some(materials) = app
        .world
        .get_resource_mut::<acacia_material::MaterialStore>()
    {
        if !materials.contains(material_id) {
            materials.insert(
                material_id,
                acacia_material::UnlitMaterial {
                    base_color: [0.2, 0.65, 1.0, 1.0],
                    ..Default::default()
                },
            );
        }
    }

    let entity = acacia_node::create_node(&mut app.world, acacia_node::NodeDimension::D3);
    app.world.add_component(
        entity,
        acacia_render::MeshFilter {
            mesh,
            lod_meshes: Vec::new(),
        },
    );
    app.world.add_component(
        entity,
        acacia_render::MeshRenderer {
            material: material_id,
            enabled: true,
            sort_layer: 0,
            sort_order: 0,
            casts_shadows: false,
        },
    );
}

#[cfg(not(target_arch = "wasm32"))]
fn collect_files(dir: &std::path::Path) -> Result<Vec<std::path::PathBuf>, std::io::Error> {
    let mut files = Vec::new();
    collect_files_inner(dir, &mut files)?;
    Ok(files)
}

#[cfg(not(target_arch = "wasm32"))]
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

#[cfg(all(not(target_arch = "wasm32"), feature = "internal-window"))]
pub fn run_native() -> Result<(), acacia_winit::WinitError> {
    init_logging();
    acacia_winit::run_winit(build_app())
}

#[no_mangle]
#[cfg(not(target_arch = "wasm32"))]
pub extern "C" fn acacia_runtime_entry() {
    init_logging();
    let mut app = build_app();
    app.run_once();
}

#[cfg(all(
    not(target_os = "android"),
    not(target_arch = "wasm32"),
    feature = "internal-window"
))]
#[no_mangle]
pub extern "C" fn acacia_runtime_run_native() {
    init_logging();
    if let Err(err) = acacia_winit::run_winit(build_app()) {
        tracing::error!("acacia runtime failed: {err}");
    }
}

#[cfg(all(target_os = "android", feature = "internal-window"))]
#[no_mangle]
fn android_main(android_app: acacia_winit::AndroidApp) {
    init_logging();
    // Extract APK-bundled assets to internal storage and point
    // `ACACIA_DATA_DIR` at them before `build_app()` boots the project, since
    // boot reads asset data and managed scripts from that directory.
    acacia_winit::prepare_android_assets(&android_app);
    if let Err(err) = acacia_winit::run_android(build_app(), android_app) {
        tracing::error!("acacia runtime failed: {err}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let macos =
            data_dir_candidates(Some(Path::new("/Apps/Game.app/Contents/MacOS/Game")), None);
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
        apply_runtime_config(&mut app, &config);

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
        apply_runtime_config(&mut app, &config);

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
        apply_runtime_config(&mut app, &config);

        let scale = app
            .world
            .get_resource::<acacia_render2d::YSortScale>()
            .expect("SpritePlugin should default the YSortScale resource");
        assert_eq!(scale.0, 1.0);
    }

    #[cfg(all(feature = "acacia-render2d", feature = "acacia-render2d"))]
    #[test]
    fn runtime_2d_group_draws_tilemaps_before_sprites() {
        let config = runtime_2d_config();

        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_resource(acacia_render::RenderPipeline::new());
        apply_runtime_config(&mut app, &config);

        let pipeline = app.world.resource::<acacia_render::RenderPipeline>();
        let features: Vec<&'static str> =
            pipeline.feature_info().iter().map(|info| info.id).collect();
        let tilemap = features
            .iter()
            .position(|id| *id == "acacia::tilemap")
            .expect("runtime 2D group should register tilemap rendering");
        let sprite = features
            .iter()
            .position(|id| *id == "acacia::render2d")
            .expect("runtime 2D group should register sprite rendering");

        assert!(
            tilemap < sprite,
            "runtime 2D group must render tilemaps before sprites; features: {features:?}"
        );
    }

    #[cfg(all(
        feature = "acacia-render2d",
        feature = "acacia-ui",
        feature = "acacia-video"
    ))]
    #[test]
    fn runtime_2d_only_tail_targets_graph_output() {
        let config = runtime_2d_config();

        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        add_platform_plugins_before_render_core(&mut app, &config);
        app.add_plugin(acacia_render::RenderCorePlugin);
        add_2d_render_pipeline(&mut app);
        apply_runtime_config(&mut app, &config);
        add_2d_tail_plugins(&mut app, &config);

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

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn runtime_2d_only_skips_project_renderer_merge() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        static APPLY_CALLS: AtomicUsize = AtomicUsize::new(0);

        unsafe extern "C" fn fake_enter(
            _buf_ptr: *const u8,
            _buf_len: i32,
            _out_buf_ptr: *mut *mut u8,
            _out_buf_len: *mut i32,
        ) -> i32 {
            0
        }
        unsafe extern "C" fn fake_apply() -> i32 {
            APPLY_CALLS.fetch_add(1, Ordering::SeqCst);
            0
        }
        unsafe extern "C" fn fake_free(_ptr: *mut u8) {}

        APPLY_CALLS.store(0, Ordering::SeqCst);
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
            0,
            "2D-only runtimes must not merge 3D renderer assets into the 2D pipeline"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn runtime_3d_applies_project_renderer_merge() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        static APPLY_CALLS: AtomicUsize = AtomicUsize::new(0);

        unsafe extern "C" fn fake_enter(
            _buf_ptr: *const u8,
            _buf_len: i32,
            _out_buf_ptr: *mut *mut u8,
            _out_buf_len: *mut i32,
        ) -> i32 {
            0
        }
        unsafe extern "C" fn fake_apply() -> i32 {
            APPLY_CALLS.fetch_add(1, Ordering::SeqCst);
            0
        }
        unsafe extern "C" fn fake_free(_ptr: *mut u8) {}

        APPLY_CALLS.store(0, Ordering::SeqCst);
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
    }

    #[cfg(feature = "acacia-video")]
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
        add_platform_plugins_before_render_core(&mut app, &config);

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
        world.register_component::<acacia_ecs::PendingScriptFields>("PendingScriptFields");
        let mut pending = acacia_ecs::PendingScriptFields::default();
        pending
            .scripts
            .insert("Game.Scripts.Spawned".to_string(), Vec::new());
        world.add_component(entity, pending);

        attach_pending_managed_scripts(&mut world);
        assert_eq!(ENTER_CALLS.load(Ordering::SeqCst), 1);
        assert!(
            world
                .get_component::<acacia_ecs::PendingScriptFields>(entity)
                .is_none(),
            "pending script fields must be consumed by the attach pass"
        );

        // The per-frame drain must not re-enter managed code once consumed.
        attach_pending_managed_scripts(&mut world);
        assert_eq!(ENTER_CALLS.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn attach_pending_managed_scripts_syncs_authored_field_blob() {
        use std::alloc::Layout;
        use std::sync::Mutex;

        static SYNCED_BLOB: Mutex<Option<Vec<u8>>> = Mutex::new(None);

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
        unsafe extern "C" fn fake_sync_from_ecs(
            _gc_handle: u64,
            blob_ptr: *const u8,
            blob_size: u32,
        ) {
            let bytes =
                unsafe { std::slice::from_raw_parts(blob_ptr, blob_size as usize) }.to_vec();
            *SYNCED_BLOB.lock().unwrap() = Some(bytes);
        }

        *SYNCED_BLOB.lock().unwrap() = None;

        let mut world = acacia_ecs::World::new();
        world.insert_resource(acacia_scripting::dispatch::ManagedPlayDispatcher {
            enter: fake_enter,
            exit: None,
            free: fake_free,
            apply_project_renderer: None,
        });

        let type_id = acacia_ecs::ScriptTypeId(script_type_id_from_name(SCRIPT_NAME));
        let script_component_id = acacia_core::ComponentTypeId::next_dynamic();
        world.component_registry_mut().register_by_id(
            script_component_id,
            Layout::new::<acacia_ecs::ScriptSlot>(),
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

        let mut script_types = acacia_ecs::ScriptTypeMap::new();
        script_types.register(
            type_id,
            SCRIPT_NAME.to_string(),
            acacia_ecs::CallbackMask::NONE,
            script_component_id,
        );
        script_types.register_field_blob(type_id, blob_component_id, 16, 16);
        world.insert_resource(script_types);

        let mut field_map = acacia_scripting::field_map::FieldMapResource::from_entries(vec![
            acacia_scripting::field_map::FieldBlobEntry {
                type_id: type_id.0,
                blob_size: 16,
                blob_alignment: 16,
                fields: vec![acacia_scripting::field_map::FieldEntry {
                    type_tag: acacia_scripting::field_map::FIELD_TAG_ASSET_REF,
                    ecs_offset: 0,
                    name: "MusicLoop".to_string(),
                }],
                dynamic_fields: Vec::new(),
            },
        ]);
        field_map.register_name(SCRIPT_NAME.to_string(), type_id.0);
        world.insert_resource(field_map);

        let mut dispatcher = acacia_scripting::dispatch::ScriptDispatcher::new();
        dispatcher.on_sync_from_ecs = Some(fake_sync_from_ecs);
        world.insert_resource(dispatcher);

        let entity = world.spawn();
        world.register_component::<acacia_ecs::PendingScriptFields>("PendingScriptFields");
        let mut pending = acacia_ecs::PendingScriptFields::default();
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
                .get_component::<acacia_ecs::PendingScriptFields>(entity)
                .is_none(),
            "pending script fields must still be consumed after attach"
        );
        let expected = uuid::Uuid::parse_str(ASSET_ID).unwrap();
        assert_eq!(
            SYNCED_BLOB.lock().unwrap().as_deref(),
            Some(expected.as_bytes().as_slice()),
            "attached script must receive authored field bytes during SyncFromEcs"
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
        world.register_component::<acacia_ecs::PendingScriptFields>("PendingScriptFields");
        let mut pending = acacia_ecs::PendingScriptFields::default();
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
        world.register_component::<acacia_ecs::PendingScriptFields>("PendingScriptFields");
        let mut pending = acacia_ecs::PendingScriptFields::default();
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

    #[test]
    fn persistence_protection_defaults_to_disabled() {
        let config = RuntimeConfig::default();
        let protection = persistence_protection_from_config(&config).unwrap();
        assert!(protection.is_none());
    }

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
}
