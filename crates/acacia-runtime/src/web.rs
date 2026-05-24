//! Web (wasm32-unknown-unknown) boot path.
//!
//! On native, `acacia_runtime::run_native` builds the App, registers plugins,
//! mounts a `LocalProvider`-backed `AssetServer`, loads the startup node off
//! the filesystem, and hands control to winit's event loop. None of that
//! works on wasm — there is no filesystem, no thread pool, and adapter
//! selection is async.
//!
//! This module reimplements the same handshake against the browser surface:
//!
//! 1. JS preloads each group file referenced in `data/catalog.toml`, plus
//!    `runtime.toml` and the startup `node.bin`/scene TOML.
//! 2. JS calls `acacia_runtime_start_web(bundle)` (a `#[wasm_bindgen]`
//!    export). The bundle is a JS object whose keys are file paths relative
//!    to the served root and values are `Uint8Array` byte blobs.
//! 3. We build the App, install the renderer plugins, populate
//!    `WebFetchProvider` from the bundle, parse `catalog.bin` into a
//!    `BinaryCatalog`, attach it to the `AssetServer`, then read the
//!    startup node and instantiate it.
//! 4. We acquire the canvas (`#acacia-canvas`), create a wgpu surface, and
//!    drive a render loop via `requestAnimationFrame`.

use std::cell::RefCell;
use std::rc::Rc;

use acacia_app::App;
use acacia_gpu::device::GpuDevice;
use acacia_gpu::surface::Surface;
use acacia_gpu::{Extent3d, TextureStore};
use acacia_render::{FrameTarget, FrameTargetKind};
use acacia_window::{WindowDescriptor, WindowState};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::HtmlCanvasElement;

const DEFAULT_CANVAS_ID: &str = "acacia-canvas";

/// Single live engine state, kept on the JS heap as an opaque pointer so the
/// rAF callback can mutate it without re-entrancy issues.
struct EngineState {
    app: App,
    surface: Surface<'static>,
    canvas_size: (u32, u32),
}

thread_local! {
    static ENGINE: RefCell<Option<Rc<RefCell<EngineState>>>> = const { RefCell::new(None) };
    static RAF_CLOSURE: RefCell<Option<Closure<dyn FnMut()>>> = const { RefCell::new(None) };
}

/// JS entry point. Bundle is a plain JS object: `{ "data/groups/foo.bin":
/// Uint8Array, "data/catalog.bin": Uint8Array, "data/runtime.toml":
/// Uint8Array, "data/scenes/main.bin": Uint8Array }`.
///
/// Returns a JS promise that resolves once the first frame has been queued.
/// Errors are surfaced through the promise rejection path.
#[wasm_bindgen]
pub async fn acacia_runtime_start_web(bundle: JsValue) -> Result<(), JsValue> {
    console_error_panic_hook::set_once();
    crate::init_logging();

    let bundle = js_sys::Object::try_from(&bundle)
        .ok_or_else(|| JsValue::from_str("bundle must be a JS object"))?;
    let preloaded = decode_bundle(bundle.clone())?;

    let canvas = lookup_canvas(DEFAULT_CANVAS_ID)?;
    let canvas_size = (canvas.width().max(1), canvas.height().max(1));

    let (gpu, surface) = build_gpu_and_surface(&canvas, canvas_size.0, canvas_size.1).await?;

    let mut app = App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    install_runtime_resources(&mut app, gpu, canvas_size);
    install_plugins(&mut app);
    let runtime_config = bootstrap_assets(&mut app, &preloaded)
        .map_err(|e| JsValue::from_str(&format!("asset bootstrap failed: {e}")))?;
    apply_runtime_config(&mut app, &runtime_config);
    load_startup_node(&mut app, &preloaded, &runtime_config)
        .map_err(|e| JsValue::from_str(&format!("startup node load failed: {e}")))?;
    ensure_visible_scene(&mut app);

    app.schedule.initialize(&mut app.world);

    let state = Rc::new(RefCell::new(EngineState {
        app,
        surface,
        canvas_size,
    }));

    ENGINE.with(|slot| {
        *slot.borrow_mut() = Some(state.clone());
    });

    schedule_next_frame();
    Ok(())
}

fn schedule_next_frame() {
    let window = web_sys::window().expect("no window");
    RAF_CLOSURE.with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot.is_none() {
            let cb = Closure::wrap(Box::new(move || {
                ENGINE.with(|engine| {
                    if let Some(state) = engine.borrow().as_ref() {
                        if let Ok(mut state) = state.try_borrow_mut() {
                            render_frame(&mut state);
                        }
                    }
                });
                schedule_next_frame();
            }) as Box<dyn FnMut()>);
            *slot = Some(cb);
        }
        if let Some(cb) = slot.as_ref() {
            let _ = window.request_animation_frame(cb.as_ref().unchecked_ref());
        }
    });
}

fn render_frame(state: &mut EngineState) {
    // Resize-aware: if the canvas changed size (CSS-driven layout), update the
    // surface and ScreenSize. We poll the canvas dimensions every frame which
    // is cheap.
    if let Some(canvas) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.get_element_by_id(DEFAULT_CANVAS_ID))
        .and_then(|e| e.dyn_into::<HtmlCanvasElement>().ok())
    {
        let cw = canvas.width().max(1);
        let ch = canvas.height().max(1);
        if (cw, ch) != state.canvas_size {
            state.canvas_size = (cw, ch);
            if let Some(gpu) = state.app.world.get_resource::<GpuDevice>() {
                state.surface.resize(gpu, cw, ch);
            }
            if let Some(ws) = state.app.world.get_resource_mut::<WindowState>() {
                ws.width = cw;
                ws.height = ch;
                ws.resized = true;
            }
        }
    }

    let frame = state.surface.acquire();
    let frame = match frame {
        Ok(f) => f,
        Err(err) => {
            tracing::warn!("acquire frame failed: {err:?}");
            return;
        }
    };
    let texture_handle = if let Some(textures) = state.app.world.get_resource_mut::<TextureStore>()
    {
        let h = textures.import_external(
            &frame.texture,
            state.surface.format(),
            Extent3d {
                width: state.canvas_size.0,
                height: state.canvas_size.1,
                depth_or_array_layers: 1,
            },
            1,
        );
        state.app.world.insert_resource(FrameTarget::imported(
            FrameTargetKind::Swapchain,
            h,
            state.canvas_size.0,
            state.canvas_size.1,
            state.surface.format(),
        ));
        Some(h)
    } else {
        None
    };

    state.app.update();

    if let Some(handle) = texture_handle {
        if let Some(textures) = state.app.world.get_resource_mut::<TextureStore>() {
            let _ = textures.remove_imported(handle);
        }
        state.app.world.remove_resource::<FrameTarget>();
    }
    frame.present();
}

fn install_runtime_resources(app: &mut App, gpu: GpuDevice, size: (u32, u32)) {
    use acacia_window::WindowCommands;

    app.add_resource(WindowState::from_descriptor(&WindowDescriptor {
        title: "Acacia".to_string(),
        width: size.0,
        height: size.1,
        resizable: false,
        fullscreen: acacia_app::FullscreenMode::Windowed,
        vsync: true,
        cursor_visible: true,
        cursor_grab: acacia_app::CursorLockMode::None,
    }));
    app.add_resource(WindowCommands::default());

    // GpuPlugin would normally insert the device + register the
    // per-frame stores. On wasm we constructed the device manually
    // because adapter selection is async, so do both manually here.
    app.add_resource(gpu);
    install_gpu_stores(app);
}

fn install_gpu_stores(app: &mut App) {
    use acacia_ecs::system::param::ResMut;
    use acacia_ecs::Phase;
    use acacia_gpu::{
        bind_group_store::BindGroupStore, blit_queue::BlitQueue, buffer_pool::BufferPool,
        buffer_store::BufferStore, compute_buffer::ComputeBufferRegistry,
        compute_shader::ComputeShaderRegistry, pipeline_cache::PipelineCache,
        readback::ReadbackRegistry, render_texture::RenderTextureRegistry,
        runtime_texture::Tex2DRegistry, sampler_cache::SamplerCache,
        shader_module_store::ShaderModuleStore, texture_pool::TexturePool,
        texture_store::TextureStore,
    };

    let _ = BufferPool::new();
    app.add_resource(BufferStore::new());
    app.add_resource(TextureStore::new());
    app.add_resource(TexturePool::new());
    app.add_resource(SamplerCache::new());
    app.add_resource(ShaderModuleStore::new());
    app.add_resource(BindGroupStore::new());
    app.add_resource(PipelineCache::new());
    app.add_resource(ComputeShaderRegistry::new());
    app.add_resource(ComputeBufferRegistry::new());
    app.add_resource(Tex2DRegistry::new());
    app.add_resource(RenderTextureRegistry::new());
    app.add_resource(ReadbackRegistry::new());
    app.add_resource(BlitQueue::new());
    app.add_resource(acacia_gpu::compute_shader::ComputeDispatchQueue::new());

    fn texture_pool_evict_system(
        mut pool: ResMut<TexturePool>,
        mut textures: ResMut<TextureStore>,
    ) {
        pool.evict_stale(&mut textures, 3);
    }
    app.add_system(Phase::PreRender, texture_pool_evict_system);
}

fn install_plugins(app: &mut App) {
    use acacia_ecs::Phase;

    app.add_plugin(acacia_node::NodePlugin);
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    app.add_plugin(acacia_mesh::MeshPlugin);
    app.add_plugin(acacia_image::ImagePlugin);
    app.add_plugin(acacia_animation::AnimationPlugin);
    app.add_plugin(acacia_render::RenderGraphPlugin);
    install_web_2d_render_pipeline(app);

    // 2D group: tilemaps render before sprites, both depend on Camera2D.
    app.add_plugin(acacia_sprite::SpritePlugin);
    app.add_plugin(acacia_physics2d::Physics2DPlugin);
    app.add_plugin(acacia_tilemap::TilemapPlugin);
    app.add_plugin(acacia_tilemap::TilemapRenderPlugin);
    app.add_plugin(acacia_sprite::SpriteRenderPlugin);

    app.add_exclusive_system(Phase::EarlyUpdate, sync_screen_size_from_window);
}

fn install_web_2d_render_pipeline(app: &mut App) {
    use acacia_ecs::Phase;

    if app
        .world
        .get_resource::<acacia_render::RenderPipeline>()
        .is_none()
    {
        app.add_resource(acacia_render::RenderPipeline::new());
    }
    if app
        .world
        .get_resource::<acacia_render::VisibilityBitset>()
        .is_none()
    {
        app.add_resource(acacia_render::VisibilityBitset::new());
    }
    app.schedule
        .add_exclusive_system(Phase::Render, acacia_material::render_pipeline_system);
}

fn sync_screen_size_from_window(world: &mut acacia_ecs::World) {
    let Some(window) = world.get_resource::<WindowState>() else {
        return;
    };
    let width = window.width;
    let height = window.height;
    if width == 0 || height == 0 {
        return;
    }
    let needs_update = world
        .get_resource::<acacia_sprite::ScreenSize>()
        .map(|s| s.width != width || s.height != height)
        .unwrap_or(true);
    if needs_update {
        world.insert_resource(acacia_sprite::ScreenSize { width, height });
    }
}

// ---------------------------------------------------------------------------
// Asset bootstrap
// ---------------------------------------------------------------------------

#[derive(Default, serde::Deserialize)]
struct WebRuntimeConfig {
    #[serde(default)]
    project_name: String,
    #[serde(default)]
    startup_scene: Option<String>,
    #[serde(default)]
    startup_node_bin: Option<String>,
    #[serde(default)]
    plugins: Vec<String>,
    #[serde(default)]
    isometric_angle: Option<f32>,
}

struct PreloadedBundle {
    files: std::collections::HashMap<String, Vec<u8>>,
}

impl PreloadedBundle {
    fn get(&self, key: &str) -> Option<&Vec<u8>> {
        self.files.get(key)
    }
}

fn decode_bundle(bundle: js_sys::Object) -> Result<PreloadedBundle, JsValue> {
    use std::collections::HashMap;
    let entries = js_sys::Object::entries(&bundle);
    let mut files = HashMap::new();
    for entry in entries.iter() {
        let pair = js_sys::Array::from(&entry);
        let key = pair
            .get(0)
            .as_string()
            .ok_or_else(|| JsValue::from_str("bundle keys must be strings"))?;
        let value = pair.get(1);
        let bytes: Vec<u8> = if value.is_instance_of::<js_sys::Uint8Array>() {
            js_sys::Uint8Array::from(value).to_vec()
        } else if value.is_instance_of::<js_sys::ArrayBuffer>() {
            js_sys::Uint8Array::new(&value).to_vec()
        } else {
            return Err(JsValue::from_str(&format!(
                "bundle entry {key} must be Uint8Array or ArrayBuffer"
            )));
        };
        files.insert(key, bytes);
    }
    Ok(PreloadedBundle { files })
}

fn bootstrap_assets(app: &mut App, bundle: &PreloadedBundle) -> Result<WebRuntimeConfig, String> {
    let server = app.world.resource_mut::<acacia_loader::AssetServer>();

    let mut catalog_loaded = false;
    if let Some(bytes) = bundle.get("data/catalog.bin") {
        let catalog = acacia_loader::BinaryCatalog::from_bytes(bytes)
            .map_err(|e| format!("catalog.bin parse failed: {e}"))?;
        server.add_catalog(catalog);
        catalog_loaded = true;
    } else {
        tracing::warn!("bundle missing data/catalog.bin; asset loads will fail");
    }

    let mut provider = acacia_loader::WebFetchProvider::new();
    for (name, bytes) in &bundle.files {
        // Catalog references are relative to the data directory (e.g.
        // `groups/tiles.bin`), but the bundle is rooted one level up. Strip
        // the leading `data/` so providers see the same keys the catalog
        // does on native.
        let key = name.strip_prefix("data/").unwrap_or(name.as_str());
        if key.starts_with("groups/") {
            provider.insert_group(key.to_string(), bytes.clone());
        }
    }
    tracing::info!(
        "WebFetchProvider populated with {} group files (catalog: {catalog_loaded})",
        provider.group_count()
    );
    server.add_provider(provider);

    let runtime_toml = bundle
        .get("data/runtime.toml")
        .ok_or_else(|| "bundle missing data/runtime.toml".to_string())?;
    let runtime_text =
        std::str::from_utf8(runtime_toml).map_err(|e| format!("runtime.toml not utf-8: {e}"))?;
    let config: WebRuntimeConfig =
        toml::from_str(runtime_text).map_err(|e| format!("runtime.toml parse failed: {e}"))?;

    if !config.project_name.is_empty() {
        if let Some(window) = app.world.get_resource_mut::<WindowState>() {
            window.title = config.project_name.clone();
        }
    }
    Ok(config)
}

fn apply_runtime_config(app: &mut App, config: &WebRuntimeConfig) {
    for group in &config.plugins {
        if group == "2D" {
            if let Some(angle) = config.isometric_angle {
                app.add_resource(acacia_sprite::IsometricProjection::from_angle_degrees(
                    angle,
                ));
            }
        } else if group != "3D" {
            tracing::warn!("unknown plugin group '{group}' in runtime.toml; skipping");
        }
    }
}

fn load_startup_node(
    app: &mut App,
    bundle: &PreloadedBundle,
    config: &WebRuntimeConfig,
) -> Result<(), String> {
    let Some(node_path) = config.startup_node_bin.as_deref() else {
        tracing::info!("no startup node configured; running default scene");
        return Ok(());
    };
    let key = format!("data/{node_path}");
    let bytes = bundle
        .get(&key)
        .ok_or_else(|| format!("bundle missing startup node {key}"))?;

    // Mirror the native ACND-binary-or-TOML fallback that the engine's CLI
    // emits.
    let node_file = match acacia_node::binary::read_binary(bytes) {
        Ok(nf) => nf,
        Err(_) => {
            let text =
                std::str::from_utf8(bytes).map_err(|e| format!("startup node not utf-8: {e}"))?;
            toml::from_str::<acacia_node::NodeFile>(text)
                .map_err(|e| format!("startup node TOML parse failed: {e}"))?
        }
    };

    let load = acacia_node::load_node_file_into_world(&mut app.world, &node_file)
        .map_err(|e| format!("load_node_file_into_world failed: {e}"))?;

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
            path: node_path.to_string(),
            root_entities: load.root_entities,
        });
    tracing::info!(
        "loaded startup node {} ({} entities)",
        node_path,
        load.all_entities.len()
    );
    Ok(())
}

fn ensure_visible_scene(app: &mut App) {
    let has_camera_2d = app.world.all_entities().any(|entity| {
        app.world
            .get_component::<acacia_sprite::Camera2D>(entity)
            .is_some()
    });
    let has_sprite = app.world.all_entities().any(|entity| {
        app.world
            .get_component::<acacia_sprite::SpriteRenderer>(entity)
            .is_some()
    });
    let has_tilemap = app.world.all_entities().any(|entity| {
        app.world
            .get_component::<acacia_tilemap::Tilemap>(entity)
            .is_some()
    });
    if !(has_camera_2d || has_sprite || has_tilemap) {
        tracing::warn!("scene contains no 2D camera or renderables; canvas will be blank");
    }
    if !has_camera_2d {
        spawn_default_camera_2d(app);
    }
}

fn spawn_default_camera_2d(app: &mut App) {
    let entity = acacia_node::create_node(&mut app.world);
    let transform = acacia_ecs::GlobalTransform {
        position: glam::Vec3::new(0.0, 0.0, 4.0),
        rotation: glam::Quat::IDENTITY,
        scale: glam::Vec3::ONE,
    };
    app.world.add_component(
        entity,
        acacia_ecs::LocalTransform {
            position: transform.position,
            rotation: transform.rotation,
            scale: transform.scale,
        },
    );
    app.world.add_component(entity, transform);
    app.world
        .add_component(entity, acacia_sprite::Camera2D::default());
}

// ---------------------------------------------------------------------------
// Surface / GPU init
// ---------------------------------------------------------------------------

fn lookup_canvas(id: &str) -> Result<HtmlCanvasElement, JsValue> {
    let window = web_sys::window().ok_or_else(|| JsValue::from_str("no window"))?;
    let document = window
        .document()
        .ok_or_else(|| JsValue::from_str("no document"))?;
    let element = document
        .get_element_by_id(id)
        .ok_or_else(|| JsValue::from_str(&format!("no canvas with id {id}")))?;
    element
        .dyn_into::<HtmlCanvasElement>()
        .map_err(|_| JsValue::from_str("#acacia-canvas is not an HTMLCanvasElement"))
}

async fn build_gpu_and_surface(
    canvas: &HtmlCanvasElement,
    width: u32,
    height: u32,
) -> Result<(GpuDevice, Surface<'static>), JsValue> {
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
        backends: wgpu::Backends::BROWSER_WEBGPU | wgpu::Backends::GL,
        ..Default::default()
    });

    let surface_target = wgpu::SurfaceTarget::Canvas(canvas.clone());
    let raw_surface = instance
        .create_surface(surface_target)
        .map_err(|e| JsValue::from_str(&format!("create_surface failed: {e}")))?;

    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&raw_surface),
            force_fallback_adapter: false,
        })
        .await
        .ok_or_else(|| JsValue::from_str("no compatible wgpu adapter"))?;

    let info = adapter.get_info();
    tracing::info!(
        "wasm wgpu adapter: {} ({:?}, {:?})",
        info.name,
        info.device_type,
        info.backend
    );

    let limits = wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits());
    let supported_features = adapter.features();
    let mut required_features = wgpu::Features::empty();
    for feature in [
        wgpu::Features::TEXTURE_COMPRESSION_BC,
        wgpu::Features::TEXTURE_COMPRESSION_ETC2,
        wgpu::Features::TEXTURE_COMPRESSION_ASTC,
    ] {
        if supported_features.contains(feature) {
            required_features |= feature;
        }
    }
    let (device, queue) = adapter
        .request_device(
            &wgpu::DeviceDescriptor {
                label: Some("acacia-web"),
                required_features,
                required_limits: limits,
                ..Default::default()
            },
            None,
        )
        .await
        .map_err(|e| JsValue::from_str(&format!("request_device failed: {e}")))?;

    let gpu = GpuDevice::from_parts(instance, adapter, device, queue);
    let surface = Surface::from_existing(&gpu, raw_surface, width, height)
        .map_err(|e| JsValue::from_str(&format!("Surface init failed: {e}")))?;
    Ok((gpu, surface))
}
