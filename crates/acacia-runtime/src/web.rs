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
use std::sync::{Arc, Mutex};

use acacia_app::App;
use acacia_gpu::device::GpuDevice;
use acacia_gpu::surface::Surface;
use acacia_gpu::{Extent3d, TextureStore};
use acacia_render::{FrameTarget, FrameTargetKind};
use acacia_window::{WindowDescriptor, WindowState};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{HtmlCanvasElement, KeyboardEvent, MouseEvent, WheelEvent};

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
    install_plugins(&mut app, &canvas)?;
    let runtime_config = bootstrap_assets(&mut app, &preloaded)
        .map_err(|e| JsValue::from_str(&format!("asset bootstrap failed: {e}")))?;
    apply_runtime_config(&mut app, &runtime_config);
    configure_web_persistence(&mut app, &runtime_config);
    install_wasm_managed_runtime(&mut app)?;
    // Pre-populate DataBridge with every .acaciadata before scripts run so
    // Assets.Load<T : AcaciaData> from inside Update short-circuits at
    // DataBridge.GetCached and avoids the nested-FFI world-borrow path.
    // Same ordering as native: after managed-runtime init, before startup
    // node load and script attach.
    acacia_scripting::ffi::data_asset::pre_cache_acaciadata(&mut app.world, None);
    load_startup_node(&mut app, &preloaded, &runtime_config)
        .map_err(|e| JsValue::from_str(&format!("startup node load failed: {e}")))?;
    crate::attach_pending_managed_scripts(&mut app);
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

#[wasm_bindgen]
pub fn acacia_runtime_set_node_position_2d(name: &str, x: f32, y: f32) -> Result<(), JsValue> {
    with_engine_mut(|state| {
        let entity = find_entity_by_name(&state.app.world, name)
            .ok_or_else(|| JsValue::from_str(&format!("node not found: {name}")))?;
        let Some(transform) = state
            .app
            .world
            .get_component_mut::<acacia_ecs::transform2d::LocalTransform2D>(entity)
        else {
            return Err(JsValue::from_str(&format!(
                "node has no LocalTransform2D: {name}"
            )));
        };
        transform.position = glam::Vec2::new(x, y);
        Ok(())
    })
}

#[wasm_bindgen]
pub fn acacia_runtime_set_node_enabled(name: &str, enabled: bool) -> Result<(), JsValue> {
    with_engine_mut(|state| {
        let entity = find_entity_by_name(&state.app.world, name)
            .ok_or_else(|| JsValue::from_str(&format!("node not found: {name}")))?;
        state.app.world.set_active(entity, enabled);
        Ok(())
    })
}

#[wasm_bindgen]
pub fn acacia_runtime_set_sprite_renderer_sprite(
    name: &str,
    sprite_id: &str,
    flip_x: bool,
) -> Result<(), JsValue> {
    with_engine_mut(|state| {
        let entity = find_entity_by_name(&state.app.world, name)
            .ok_or_else(|| JsValue::from_str(&format!("node not found: {name}")))?;
        let asset_id = sprite_id
            .parse::<acacia_core::AssetId>()
            .map_err(|err| JsValue::from_str(&format!("invalid sprite id {sprite_id}: {err}")))?;
        let sprite = state
            .app
            .world
            .get_resource::<acacia_loader::AssetServer>()
            .ok_or_else(|| JsValue::from_str("AssetServer missing"))?
            .load::<acacia_sprite::Sprite>(asset_id);
        let Some(renderer) = state
            .app
            .world
            .get_component_mut::<acacia_sprite::SpriteRenderer>(entity)
        else {
            return Err(JsValue::from_str(&format!(
                "node has no SpriteRenderer: {name}"
            )));
        };
        renderer.sprite = sprite;
        renderer
            .flags
            .set(acacia_sprite::renderer::FLAG_FLIP_X, flip_x);
        Ok(())
    })
}

fn with_engine_mut<F>(f: F) -> Result<(), JsValue>
where
    F: FnOnce(&mut EngineState) -> Result<(), JsValue>,
{
    ENGINE.with(|engine| {
        let engine = engine.borrow();
        let state = engine
            .as_ref()
            .ok_or_else(|| JsValue::from_str("Acacia runtime is not running"))?;
        let mut state = state
            .try_borrow_mut()
            .map_err(|_| JsValue::from_str("Acacia runtime is busy"))?;
        f(&mut state)
    })
}

fn find_entity_by_name(world: &acacia_ecs::World, name: &str) -> Option<acacia_core::Entity> {
    world.all_entities().find(|entity| {
        world
            .get_component::<acacia_ecs::tags::Name>(*entity)
            .map(|node_name| node_name.as_str() == name)
            .unwrap_or(false)
    })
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

fn install_plugins(app: &mut App, canvas: &HtmlCanvasElement) -> Result<(), JsValue> {
    use acacia_ecs::Phase;

    app.add_plugin(acacia_node::NodePlugin);
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    app.add_plugin(acacia_input::InputPlugin);
    app.add_plugin(acacia_scripting::ScriptingPlugin);
    install_web_input_provider(app, canvas)?;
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
    Ok(())
}

struct WebInputProvider {
    queue: Arc<Mutex<Vec<acacia_input::RawInputEvent>>>,
    devices: Vec<acacia_input::provider::DeviceInfo>,
}

impl WebInputProvider {
    fn new(queue: Arc<Mutex<Vec<acacia_input::RawInputEvent>>>) -> Self {
        use acacia_input::provider::{ControlInfo, DeviceInfo};
        use acacia_input::ControlBindingKind;

        Self {
            queue,
            devices: vec![
                DeviceInfo {
                    id: acacia_input::DeviceId(1),
                    device_type: "Mouse",
                    name: "Mouse".to_string(),
                    controls: vec![
                        ControlInfo::new("Position", ControlBindingKind::Vector2),
                        ControlInfo::new("Delta", ControlBindingKind::Vector2),
                        ControlInfo::new("ScrollDelta", ControlBindingKind::Vector2),
                        ControlInfo::new("LeftButton", ControlBindingKind::Button),
                        ControlInfo::new("RightButton", ControlBindingKind::Button),
                        ControlInfo::new("MiddleButton", ControlBindingKind::Button),
                    ],
                },
                DeviceInfo {
                    id: acacia_input::DeviceId(2),
                    device_type: "Keyboard",
                    name: "Keyboard".to_string(),
                    controls: keyboard_device_controls(),
                },
            ],
        }
    }
}

impl acacia_input::InputProvider for WebInputProvider {
    fn poll(&mut self, events: &mut Vec<acacia_input::RawInputEvent>) {
        if let Ok(mut queue) = self.queue.lock() {
            events.extend(queue.drain(..));
        }
    }

    fn devices(&self) -> &[acacia_input::provider::DeviceInfo] {
        &self.devices
    }

    fn set_haptics(
        &mut self,
        _device_id: acacia_input::DeviceId,
        _low: f32,
        _high: f32,
        _duration_secs: f32,
    ) {
    }

    fn stop_haptics(&mut self, _device_id: acacia_input::DeviceId) {}
}

fn keyboard_device_controls() -> Vec<acacia_input::provider::ControlInfo> {
    use acacia_input::provider::ControlInfo;
    use acacia_input::ControlBindingKind;

    [
        "Space",
        "Enter",
        "Escape",
        "Tab",
        "Backspace",
        "LeftShift",
        "RightShift",
        "LeftCtrl",
        "RightCtrl",
        "LeftAlt",
        "RightAlt",
        "ArrowUp",
        "ArrowDown",
        "ArrowLeft",
        "ArrowRight",
        "A",
        "B",
        "C",
        "D",
        "E",
        "F",
        "G",
        "H",
        "I",
        "J",
        "K",
        "L",
        "M",
        "N",
        "O",
        "P",
        "Q",
        "R",
        "S",
        "T",
        "U",
        "V",
        "W",
        "X",
        "Y",
        "Z",
        "Alpha0",
        "Alpha1",
        "Alpha2",
        "Alpha3",
        "Alpha4",
        "Alpha5",
        "Alpha6",
        "Alpha7",
        "Alpha8",
        "Alpha9",
        "F1",
        "F2",
        "F3",
        "F4",
        "F5",
        "F6",
        "F7",
        "F8",
        "F9",
        "F10",
        "F11",
        "F12",
    ]
    .into_iter()
    .map(|name| ControlInfo::new(name, ControlBindingKind::Button))
    .collect()
}

fn install_web_input_provider(app: &mut App, canvas: &HtmlCanvasElement) -> Result<(), JsValue> {
    let queue = Arc::new(Mutex::new(Vec::new()));
    if let Some(input) = app.world.get_resource_mut::<acacia_input::InputResource>() {
        input.add_provider(Box::new(WebInputProvider::new(queue.clone())));
    }

    let canvas_target: &web_sys::EventTarget = canvas.as_ref();
    {
        let queue = queue.clone();
        let canvas = canvas.clone();
        let closure = Closure::wrap(Box::new(move |event: MouseEvent| {
            event.prevent_default();
            push_mouse_position(&queue, &canvas, &event);
        }) as Box<dyn FnMut(MouseEvent)>);
        canvas_target
            .add_event_listener_with_callback("mousemove", closure.as_ref().unchecked_ref())?;
        closure.forget();
    }
    {
        let queue = queue.clone();
        let canvas = canvas.clone();
        let closure = Closure::wrap(Box::new(move |event: MouseEvent| {
            event.prevent_default();
            push_mouse_position(&queue, &canvas, &event);
            if let Some(control) = mouse_button_control(event.button()) {
                push_input_event(
                    &queue,
                    1,
                    format!("Mouse/{control}"),
                    acacia_input::ActionValue::Bool(true),
                );
            }
        }) as Box<dyn FnMut(MouseEvent)>);
        canvas_target
            .add_event_listener_with_callback("mousedown", closure.as_ref().unchecked_ref())?;
        closure.forget();
    }
    {
        let queue = queue.clone();
        let canvas = canvas.clone();
        let closure = Closure::wrap(Box::new(move |event: MouseEvent| {
            event.prevent_default();
            push_mouse_position(&queue, &canvas, &event);
            if let Some(control) = mouse_button_control(event.button()) {
                push_input_event(
                    &queue,
                    1,
                    format!("Mouse/{control}"),
                    acacia_input::ActionValue::Bool(false),
                );
            }
        }) as Box<dyn FnMut(MouseEvent)>);
        canvas_target
            .add_event_listener_with_callback("mouseup", closure.as_ref().unchecked_ref())?;
        closure.forget();
    }
    {
        let queue = queue.clone();
        let closure = Closure::wrap(Box::new(move |event: WheelEvent| {
            event.prevent_default();
            push_input_event(
                &queue,
                1,
                "Mouse/ScrollDelta".to_string(),
                acacia_input::ActionValue::Vector2([
                    event.delta_x() as f32,
                    event.delta_y() as f32,
                ]),
            );
        }) as Box<dyn FnMut(WheelEvent)>);
        canvas_target
            .add_event_listener_with_callback("wheel", closure.as_ref().unchecked_ref())?;
        closure.forget();
    }

    let window = web_sys::window().ok_or_else(|| JsValue::from_str("no window"))?;
    let window_target: &web_sys::EventTarget = window.as_ref();
    {
        let queue = queue.clone();
        let closure = Closure::wrap(Box::new(move |event: KeyboardEvent| {
            if event_target_accepts_text(&event) {
                return;
            }
            if let Some(control) = keyboard_code_control(&event.code()) {
                event.prevent_default();
                push_input_event(
                    &queue,
                    2,
                    format!("Keyboard/{control}"),
                    acacia_input::ActionValue::Bool(true),
                );
            }
        }) as Box<dyn FnMut(KeyboardEvent)>);
        window_target
            .add_event_listener_with_callback("keydown", closure.as_ref().unchecked_ref())?;
        closure.forget();
    }
    {
        let queue = queue.clone();
        let closure = Closure::wrap(Box::new(move |event: KeyboardEvent| {
            if event_target_accepts_text(&event) {
                return;
            }
            if let Some(control) = keyboard_code_control(&event.code()) {
                event.prevent_default();
                push_input_event(
                    &queue,
                    2,
                    format!("Keyboard/{control}"),
                    acacia_input::ActionValue::Bool(false),
                );
            }
        }) as Box<dyn FnMut(KeyboardEvent)>);
        window_target
            .add_event_listener_with_callback("keyup", closure.as_ref().unchecked_ref())?;
        closure.forget();
    }

    Ok(())
}

fn event_target_accepts_text(event: &KeyboardEvent) -> bool {
    let Some(target) = event.target() else {
        return false;
    };
    let Ok(element) = target.dyn_into::<web_sys::Element>() else {
        return false;
    };
    let tag = element.tag_name().to_ascii_lowercase();
    if matches!(tag.as_str(), "input" | "textarea" | "select") {
        return true;
    }
    element
        .get_attribute("contenteditable")
        .is_some_and(|value| value.eq_ignore_ascii_case("true") || value.is_empty())
}

fn push_mouse_position(
    queue: &Arc<Mutex<Vec<acacia_input::RawInputEvent>>>,
    canvas: &HtmlCanvasElement,
    event: &MouseEvent,
) {
    let rect = canvas.get_bounding_client_rect();
    let scale_x = if rect.width() > 0.0 {
        canvas.width() as f32 / rect.width() as f32
    } else {
        1.0
    };
    let scale_y = if rect.height() > 0.0 {
        canvas.height() as f32 / rect.height() as f32
    } else {
        1.0
    };
    let x = (event.client_x() as f32 - rect.left() as f32) * scale_x;
    let y = (event.client_y() as f32 - rect.top() as f32) * scale_y;
    push_input_event(
        queue,
        1,
        "Mouse/Position".to_string(),
        acacia_input::ActionValue::Vector2([x, y]),
    );
}

fn push_input_event(
    queue: &Arc<Mutex<Vec<acacia_input::RawInputEvent>>>,
    device_id: u32,
    control_path: String,
    value: acacia_input::ActionValue,
) {
    if let Ok(mut queue) = queue.lock() {
        queue.push(acacia_input::RawInputEvent {
            device_id: acacia_input::DeviceId(device_id),
            control_path,
            value,
        });
    }
}

fn mouse_button_control(button: i16) -> Option<&'static str> {
    match button {
        0 => Some("LeftButton"),
        1 => Some("MiddleButton"),
        2 => Some("RightButton"),
        _ => None,
    }
}

fn keyboard_code_control(code: &str) -> Option<&'static str> {
    match code {
        "KeyA" => Some("A"),
        "KeyB" => Some("B"),
        "KeyC" => Some("C"),
        "KeyD" => Some("D"),
        "KeyE" => Some("E"),
        "KeyF" => Some("F"),
        "KeyG" => Some("G"),
        "KeyH" => Some("H"),
        "KeyI" => Some("I"),
        "KeyJ" => Some("J"),
        "KeyK" => Some("K"),
        "KeyL" => Some("L"),
        "KeyM" => Some("M"),
        "KeyN" => Some("N"),
        "KeyO" => Some("O"),
        "KeyP" => Some("P"),
        "KeyQ" => Some("Q"),
        "KeyR" => Some("R"),
        "KeyS" => Some("S"),
        "KeyT" => Some("T"),
        "KeyU" => Some("U"),
        "KeyV" => Some("V"),
        "KeyW" => Some("W"),
        "KeyX" => Some("X"),
        "KeyY" => Some("Y"),
        "KeyZ" => Some("Z"),
        "Digit0" => Some("Alpha0"),
        "Digit1" => Some("Alpha1"),
        "Digit2" => Some("Alpha2"),
        "Digit3" => Some("Alpha3"),
        "Digit4" => Some("Alpha4"),
        "Digit5" => Some("Alpha5"),
        "Digit6" => Some("Alpha6"),
        "Digit7" => Some("Alpha7"),
        "Digit8" => Some("Alpha8"),
        "Digit9" => Some("Alpha9"),
        "Space" => Some("Space"),
        "Enter" | "NumpadEnter" => Some("Enter"),
        "Escape" => Some("Escape"),
        "Backspace" => Some("Backspace"),
        "Tab" => Some("Tab"),
        "ShiftLeft" => Some("LeftShift"),
        "ShiftRight" => Some("RightShift"),
        "ControlLeft" => Some("LeftCtrl"),
        "ControlRight" => Some("RightCtrl"),
        "AltLeft" => Some("LeftAlt"),
        "AltRight" => Some("RightAlt"),
        "ArrowUp" => Some("ArrowUp"),
        "ArrowDown" => Some("ArrowDown"),
        "ArrowLeft" => Some("ArrowLeft"),
        "ArrowRight" => Some("ArrowRight"),
        "F1" => Some("F1"),
        "F2" => Some("F2"),
        "F3" => Some("F3"),
        "F4" => Some("F4"),
        "F5" => Some("F5"),
        "F6" => Some("F6"),
        "F7" => Some("F7"),
        "F8" => Some("F8"),
        "F9" => Some("F9"),
        "F10" => Some("F10"),
        "F11" => Some("F11"),
        "F12" => Some("F12"),
        _ => None,
    }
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
    #[serde(default = "default_max_save_slots")]
    max_save_slots: u32,
    #[serde(default = "default_persistence_encryption")]
    persistence_encryption: String,
    #[serde(default = "default_persistence_integrity")]
    persistence_integrity: String,
    #[serde(default)]
    persistence_secret_key_env: Option<String>,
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

fn configure_web_persistence(app: &mut App, config: &WebRuntimeConfig) {
    let app_name = if config.project_name.is_empty() {
        "acacia"
    } else {
        config.project_name.as_str()
    };

    let encryption = match config
        .persistence_encryption
        .parse::<acacia_asset::persistence::PersistenceEncryption>()
    {
        Ok(value) => value,
        Err(err) => {
            tracing::warn!("failed to parse persistence encryption: {err}");
            return;
        }
    };
    let integrity = match config
        .persistence_integrity
        .parse::<acacia_asset::persistence::PersistenceIntegrity>()
    {
        Ok(value) => value,
        Err(err) => {
            tracing::warn!("failed to parse persistence integrity: {err}");
            return;
        }
    };

    let manager = if encryption == acacia_asset::persistence::PersistenceEncryption::None
        && integrity == acacia_asset::persistence::PersistenceIntegrity::None
    {
        acacia_asset::PersistenceManager::local_storage(app_name, config.max_save_slots)
    } else {
        let protection = acacia_asset::persistence::PersistenceProtection::from_env(
            encryption,
            integrity,
            config.persistence_secret_key_env.as_deref(),
        );
        match protection {
            Ok(protection) => acacia_asset::PersistenceManager::local_storage_with_protection(
                app_name,
                config.max_save_slots,
                protection,
            ),
            Err(err) => {
                tracing::warn!(
                    "failed to configure web persistence protection; using unprotected localStorage: {err}"
                );
                acacia_asset::PersistenceManager::local_storage(app_name, config.max_save_slots)
            }
        }
    };

    match manager {
        Ok(manager) => app.world.insert_resource(manager),
        Err(err) => tracing::warn!("failed to configure web persistence backend: {err}"),
    }
}

fn install_wasm_managed_runtime(app: &mut App) -> Result<(), JsValue> {
    app.world
        .insert_resource(acacia_scripting::wasm_ffi::wasm_dispatcher());
    app.world
        .insert_resource(acacia_scripting::wasm_ffi::wasm_data_dispatcher());
    app.world
        .insert_resource(acacia_scripting::wasm_ffi::wasm_play_dispatcher());

    let init_result = {
        let Some(_world_guard) =
            acacia_scripting::ffi::world_ptr::enter_world_ptr(&mut app.world as *mut _)
        else {
            return Err(JsValue::from_str(
                "failed to enter world pointer while initializing managed scripts",
            ));
        };
        unsafe { acacia_scripting::wasm_ffi::initialize_managed() }
    };
    if init_result != 0 {
        tracing::warn!("managed WASM runtime initialization returned {init_result}");
    }
    Ok(())
}

fn load_startup_node(
    app: &mut App,
    bundle: &PreloadedBundle,
    config: &WebRuntimeConfig,
) -> Result<(), String> {
    let Some(node_path) = config
        .startup_node_bin
        .as_deref()
        .or(config.startup_scene.as_deref())
    else {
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
