use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};
#[cfg(not(target_arch = "wasm32"))]
use std::time::{Duration, Instant};
#[cfg(target_arch = "wasm32")]
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

#[cfg(target_arch = "wasm32")]
use acacia_app::WebCanvasResizePolicy;
#[cfg(any(target_arch = "wasm32", test))]
use acacia_app::WebRenderScaleMode;
use acacia_app::{App, CursorLockMode, FullscreenMode, PlayerConfig, Time};
use acacia_ecs::FixedTimestep;
use acacia_gpu::device::GpuDevice;
use acacia_gpu::surface::Surface;
use acacia_gpu::{Extent3d, TextureStore};
use acacia_input::control_path::DeviceId;
use acacia_input::cursor::{CursorLockMode as InputCursorLockMode, CursorState};
use acacia_input::plugin::InputResource;
use acacia_input::provider::{ControlInfo, DeviceInfo, InputProvider, RawInputEvent};
use acacia_input::raw::touch::MAX_FINGERS;
use acacia_input::types::{ActionValue, ControlBindingKind};
use acacia_render::{FrameTarget, FrameTargetKind};
use acacia_window::{
    CurrentRenderWindow, WindowCommand, WindowCommands, WindowDescriptor, WindowEventKind,
    WindowEvents, WindowId as AcaciaWindowId, WindowMouseButton, WindowState, Windows,
    PRIMARY_WINDOW_ID,
};
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
// `LogicalSize` feeds desktop windows and the explicit fixed-size web policy.
// Mobile lets the OS size the window to the device screen.
#[cfg(not(any(target_os = "ios", target_os = "android")))]
use winit::dpi::LogicalSize;
use winit::event::{ElementState, Ime, MouseButton as WinitMouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy};
use winit::keyboard::{KeyCode, PhysicalKey};
#[cfg(target_os = "android")]
use winit::platform::android::{activity::AndroidApp, EventLoopBuilderExtAndroid};
#[cfg(target_arch = "wasm32")]
use winit::platform::web::{EventLoopExtWebSys, WindowAttributesExtWebSys, WindowExtWebSys};
use winit::window::{CursorGrabMode, Fullscreen, Window, WindowId as WinitWindowId};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen::{closure::Closure, JsCast};

#[derive(Debug, thiserror::Error)]
pub enum WinitError {
    #[error("failed to create event loop: {0}")]
    EventLoop(#[from] winit::error::EventLoopError),
    #[error("failed to create window: {0}")]
    OsError(#[from] winit::error::OsError),
    #[error("GPU error: {0}")]
    Gpu(#[from] acacia_gpu::GpuError),
}

#[derive(Debug, Clone, Copy)]
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
enum AcaciaEvent {
    Redraw,
}

/// An InputProvider backed by a shared queue that the winit event loop pushes into.
pub struct WinitInputProvider {
    queue: Arc<Mutex<Vec<RawInputEvent>>>,
    devices: Vec<DeviceInfo>,
}

impl WinitInputProvider {
    fn new(queue: Arc<Mutex<Vec<RawInputEvent>>>) -> Self {
        let devices = vec![
            DeviceInfo {
                id: DeviceId(0),
                device_type: "Keyboard",
                name: "Keyboard".to_string(),
                controls: keyboard_controls(),
            },
            DeviceInfo {
                id: DeviceId(1),
                device_type: "Mouse",
                name: "Mouse".to_string(),
                controls: vec![
                    ControlInfo::new("LeftButton", ControlBindingKind::Button),
                    ControlInfo::new("RightButton", ControlBindingKind::Button),
                    ControlInfo::new("MiddleButton", ControlBindingKind::Button),
                    ControlInfo::typed(
                        "Position",
                        ControlBindingKind::None,
                        acacia_input::ActionValueType::Vector2,
                    ),
                    ControlInfo::new("ScrollWheel", ControlBindingKind::Vector2),
                ],
            },
        ];
        Self { queue, devices }
    }
}

fn keyboard_controls() -> Vec<ControlInfo> {
    const NAMES: &[&str] = &[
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
    ];

    NAMES
        .iter()
        .map(|&name| ControlInfo::new(name, ControlBindingKind::Button))
        .collect()
}

#[cfg(target_arch = "wasm32")]
struct WebFramePump {
    _callback: Rc<RefCell<Option<Closure<dyn FnMut(f64)>>>>,
}

#[cfg(target_arch = "wasm32")]
impl WebFramePump {
    fn start(
        window: Arc<Window>,
        event_proxy: EventLoopProxy<AcaciaEvent>,
        frame_gate: Rc<Cell<bool>>,
    ) -> Self {
        let callback = Rc::new(RefCell::new(None));
        let callback_for_loop = callback.clone();
        let closure = Closure::<dyn FnMut(f64)>::new(move |_| {
            // Arm exactly one redraw for this animation frame. winit may surface
            // the redraw through either `RedrawRequested` (request_redraw) or the
            // user event (send_event) depending on the browser, and both are sent
            // here so the loop keeps running whichever path the browser delivers.
            // `redraw()` consumes this gate so the per-frame work (time/update/
            // present) runs at most once even though multiple redraw requests are
            // queued each frame (this pump, the redraw self-reschedule,
            // `about_to_wait`, and input handlers all funnel into `redraw()`).
            frame_gate.set(true);
            window.request_redraw();
            let _ = event_proxy.send_event(AcaciaEvent::Redraw);
            request_animation_frame(&callback_for_loop);
        });

        *callback.borrow_mut() = Some(closure);
        request_animation_frame(&callback);

        Self {
            _callback: callback,
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn request_animation_frame(callback: &Rc<RefCell<Option<Closure<dyn FnMut(f64)>>>>) {
    let Some(browser_window) = web_sys::window() else {
        return;
    };
    let callback_ref = callback.borrow();
    let Some(callback) = callback_ref.as_ref() else {
        return;
    };
    let _ = browser_window.request_animation_frame(callback.as_ref().unchecked_ref());
}

#[cfg(target_arch = "wasm32")]
fn set_web_runtime_error(text: String) {
    let Some(window) = web_sys::window() else {
        return;
    };
    let Some(document) = window.document() else {
        return;
    };
    let element = match document.get_element_by_id("acacia-error") {
        Some(element) => element,
        None => {
            let Ok(element) = document.create_element("pre") else {
                return;
            };
            element.set_id("acacia-error");
            let _ = element.set_attribute(
                "style",
                "position:fixed;inset:16px;margin:0;padding:16px;overflow:auto;color:#ffd7d7;background:#2a1010;border:1px solid #7c2d2d;font:13px/1.4 ui-monospace,SFMono-Regular,Menlo,Consolas,monospace;white-space:pre-wrap;z-index:2147483647",
            );
            if let Some(body) = document.body() {
                let _ = body.append_child(&element);
            }
            element
        }
    };
    element.set_text_content(Some(&text));
}

impl InputProvider for WinitInputProvider {
    fn poll(&mut self, events: &mut Vec<RawInputEvent>) {
        let mut queue = self.queue.lock().expect("input queue lock poisoned");
        events.append(&mut queue);
    }

    fn devices(&self) -> &[DeviceInfo] {
        &self.devices
    }

    fn set_haptics(&mut self, _device_id: DeviceId, _low: f32, _high: f32, _duration_secs: f32) {}
    fn stop_haptics(&mut self, _device_id: DeviceId) {}
}

#[cfg(target_arch = "wasm32")]
struct WebInputBridge {
    _listeners: Vec<Closure<dyn FnMut(web_sys::Event)>>,
}

#[cfg(target_arch = "wasm32")]
#[derive(Clone, Copy)]
struct WebCanvasMetrics {
    size: PhysicalSize<u32>,
    scale_factor: f64,
}

#[cfg(target_arch = "wasm32")]
impl WebInputBridge {
    fn install(
        canvas: &web_sys::HtmlCanvasElement,
        input_queue: Arc<Mutex<Vec<RawInputEvent>>>,
        window: Arc<Window>,
    ) -> Self {
        let mut listeners = Vec::new();
        // Slot table shared across the four pointer listeners so a touch contact
        // keeps the same finger index from `pointerdown` through `pointerup`.
        // The listeners run on the single-threaded JS event loop, so `RefCell`
        // is sufficient — no contention is possible.
        let touch_slots = Rc::new(RefCell::new([None; MAX_FINGERS]));
        install_pointer_listener(
            canvas,
            "pointermove",
            PointerDispatch::Position,
            input_queue.clone(),
            window.clone(),
            touch_slots.clone(),
            &mut listeners,
        );
        install_pointer_listener(
            canvas,
            "pointerdown",
            PointerDispatch::Press,
            input_queue.clone(),
            window.clone(),
            touch_slots.clone(),
            &mut listeners,
        );
        install_pointer_listener(
            canvas,
            "pointerup",
            PointerDispatch::Release,
            input_queue.clone(),
            window.clone(),
            touch_slots.clone(),
            &mut listeners,
        );
        install_pointer_listener(
            canvas,
            "pointercancel",
            PointerDispatch::Cancel,
            input_queue.clone(),
            window.clone(),
            touch_slots,
            &mut listeners,
        );
        install_keyboard_listener(
            "keydown",
            true,
            input_queue.clone(),
            window.clone(),
            &mut listeners,
        );
        install_keyboard_listener("keyup", false, input_queue, window, &mut listeners);

        Self {
            _listeners: listeners,
        }
    }
}

#[cfg(target_arch = "wasm32")]
#[derive(Clone, Copy)]
enum PointerDispatch {
    Position,
    Press,
    Release,
    Cancel,
}

#[cfg(target_arch = "wasm32")]
#[allow(clippy::type_complexity)]
fn install_pointer_listener(
    canvas: &web_sys::HtmlCanvasElement,
    event_name: &'static str,
    dispatch: PointerDispatch,
    input_queue: Arc<Mutex<Vec<RawInputEvent>>>,
    window: Arc<Window>,
    touch_slots: Rc<RefCell<[Option<i32>; MAX_FINGERS]>>,
    listeners: &mut Vec<Closure<dyn FnMut(web_sys::Event)>>,
) {
    let canvas_for_event = canvas.clone();
    let listener = Closure::<dyn FnMut(web_sys::Event)>::new(move |event: web_sys::Event| {
        let Some(pointer) = event.dyn_ref::<web_sys::PointerEvent>() else {
            return;
        };

        event.prevent_default();
        let position = canvas_pointer_position(&canvas_for_event, pointer);
        let is_touch = matches!(pointer.pointer_type().as_str(), "touch" | "pen");

        // The primary pointer (of any kind) drives the mouse cursor, mirroring
        // the browser's own mouse-event synthesis so that mouse-only content
        // keeps responding to a single touch.
        if pointer.is_primary() {
            queue_input(
                &input_queue,
                "Mouse/Position".to_string(),
                ActionValue::Vector2(position),
            );
            match dispatch {
                PointerDispatch::Position => {}
                PointerDispatch::Press => {
                    if let Some(button) = pointer_button_name(pointer.button()) {
                        queue_input(
                            &input_queue,
                            format!("Mouse/{button}"),
                            ActionValue::Bool(true),
                        );
                    }
                }
                PointerDispatch::Release => {
                    if let Some(button) = pointer_button_name(pointer.button()) {
                        queue_input(
                            &input_queue,
                            format!("Mouse/{button}"),
                            ActionValue::Bool(false),
                        );
                    }
                }
                PointerDispatch::Cancel => {
                    for button in ["LeftButton", "MiddleButton", "RightButton"] {
                        queue_input(
                            &input_queue,
                            format!("Mouse/{button}"),
                            ActionValue::Bool(false),
                        );
                    }
                }
            }
        }

        // Every touch/pen contact — primary or not — additionally drives its own
        // finger slot, so multi-touch gestures (pinch, two-finger pan) reach the
        // input system instead of being collapsed onto the single mouse cursor.
        if is_touch {
            let kind = match dispatch {
                PointerDispatch::Press => TouchKind::Began,
                PointerDispatch::Position => TouchKind::Moved,
                PointerDispatch::Release => TouchKind::Ended,
                PointerDispatch::Cancel => TouchKind::Canceled,
            };
            let mut slots = touch_slots.borrow_mut();
            if let Some(slot) = allocate_touch_slot(
                &mut slots[..],
                pointer.pointer_id(),
                kind == TouchKind::Began,
            ) {
                let pressure = Some(pointer.pressure());
                emit_touch_control_events(slot, kind, position, pressure, |control_path, value| {
                    queue_input(&input_queue, control_path.to_string(), value);
                });
                if kind.is_terminal() {
                    slots[slot] = None;
                }
            }
        }

        window.request_redraw();
    });

    if let Err(err) =
        canvas.add_event_listener_with_callback(event_name, listener.as_ref().unchecked_ref())
    {
        eprintln!("failed to install web pointer input listener for {event_name}: {err:?}");
        return;
    }
    listeners.push(listener);
}

#[cfg(target_arch = "wasm32")]
fn install_keyboard_listener(
    event_name: &'static str,
    pressed: bool,
    input_queue: Arc<Mutex<Vec<RawInputEvent>>>,
    window: Arc<Window>,
    listeners: &mut Vec<Closure<dyn FnMut(web_sys::Event)>>,
) {
    let listener = Closure::<dyn FnMut(web_sys::Event)>::new(move |event: web_sys::Event| {
        let Some(keyboard) = event.dyn_ref::<web_sys::KeyboardEvent>() else {
            return;
        };
        let Some(name) = dom_key_code_to_control_name(&keyboard.code()) else {
            return;
        };

        event.prevent_default();
        queue_input(
            &input_queue,
            format!("Keyboard/{name}"),
            ActionValue::Bool(pressed),
        );
        window.request_redraw();
    });

    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        eprintln!(
            "failed to install web keyboard input listener for {event_name}: document not found"
        );
        return;
    };
    if let Err(err) =
        document.add_event_listener_with_callback(event_name, listener.as_ref().unchecked_ref())
    {
        eprintln!("failed to install web keyboard input listener for {event_name}: {err:?}");
        return;
    }
    listeners.push(listener);
}

#[cfg(target_arch = "wasm32")]
fn canvas_pointer_position(
    canvas: &web_sys::HtmlCanvasElement,
    event: &web_sys::PointerEvent,
) -> [f32; 2] {
    let rect = canvas.get_bounding_client_rect();
    let css_width = rect.width().max(1.0);
    let css_height = rect.height().max(1.0);
    let backing_width = f64::from(canvas.width().max(1));
    let backing_height = f64::from(canvas.height().max(1));
    let x = ((f64::from(event.client_x()) - rect.left()) * backing_width / css_width)
        .clamp(0.0, backing_width);
    let y = ((f64::from(event.client_y()) - rect.top()) * backing_height / css_height)
        .clamp(0.0, backing_height);
    [x as f32, y as f32]
}

#[cfg(target_arch = "wasm32")]
fn pointer_button_name(button: i16) -> Option<&'static str> {
    match button {
        0 => Some("LeftButton"),
        1 => Some("MiddleButton"),
        2 => Some("RightButton"),
        _ => None,
    }
}

#[cfg(target_arch = "wasm32")]
fn dom_key_code_to_control_name(code: &str) -> Option<&'static str> {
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
        "Enter" => Some("Enter"),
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
        "Delete" => Some("Delete"),
        "Home" => Some("Home"),
        "End" => Some("End"),
        "PageUp" => Some("PageUp"),
        "PageDown" => Some("PageDown"),
        "Insert" => Some("Insert"),
        "CapsLock" => Some("CapsLock"),
        "Comma" => Some("Comma"),
        "Period" => Some("Period"),
        "Slash" => Some("Slash"),
        "Semicolon" => Some("Semicolon"),
        "Quote" => Some("Quote"),
        "BracketLeft" => Some("LeftBracket"),
        "BracketRight" => Some("RightBracket"),
        "Backslash" => Some("Backslash"),
        "Minus" => Some("Minus"),
        "Equal" => Some("Equals"),
        "Backquote" => Some("BackQuote"),
        _ => None,
    }
}

#[cfg(target_arch = "wasm32")]
fn queue_input(
    input_queue: &Arc<Mutex<Vec<RawInputEvent>>>,
    control_path: String,
    value: ActionValue,
) {
    input_queue
        .lock()
        .expect("input queue lock poisoned")
        .push(RawInputEvent {
            device_id: DeviceId(0),
            control_path,
            value,
        });
}

/// Engine-facing phase of a touch contact. The numeric `phase_code` matches the
/// values the input plugin decodes from `TouchScreen/FingerN/Phase`
/// (1=Began, 2=Moved, 4=Ended, 5=Canceled); Stationary/None are derived
/// engine-side each frame, so the platform never reports them.
#[derive(Clone, Copy, PartialEq, Eq)]
enum TouchKind {
    Began,
    Moved,
    Ended,
    Canceled,
}

impl TouchKind {
    fn phase_code(self) -> f32 {
        match self {
            TouchKind::Began => 1.0,
            TouchKind::Moved => 2.0,
            TouchKind::Ended => 4.0,
            TouchKind::Canceled => 5.0,
        }
    }

    fn is_terminal(self) -> bool {
        matches!(self, TouchKind::Ended | TouchKind::Canceled)
    }
}

/// Translate one platform touch contact into the control-path/value pairs the
/// input plugin consumes for a finger slot. A live contact (Began/Moved/Ended)
/// reports its position, and its pressure when the platform supplies a force; a
/// Canceled contact is already gone, so it reports phase only and the engine
/// retires the finger on the next frame.
const TOUCH_POSITION_PATHS: [&str; MAX_FINGERS] = [
    "TouchScreen/Finger0/Position",
    "TouchScreen/Finger1/Position",
    "TouchScreen/Finger2/Position",
    "TouchScreen/Finger3/Position",
    "TouchScreen/Finger4/Position",
    "TouchScreen/Finger5/Position",
    "TouchScreen/Finger6/Position",
    "TouchScreen/Finger7/Position",
    "TouchScreen/Finger8/Position",
    "TouchScreen/Finger9/Position",
];

const TOUCH_PRESSURE_PATHS: [&str; MAX_FINGERS] = [
    "TouchScreen/Finger0/Pressure",
    "TouchScreen/Finger1/Pressure",
    "TouchScreen/Finger2/Pressure",
    "TouchScreen/Finger3/Pressure",
    "TouchScreen/Finger4/Pressure",
    "TouchScreen/Finger5/Pressure",
    "TouchScreen/Finger6/Pressure",
    "TouchScreen/Finger7/Pressure",
    "TouchScreen/Finger8/Pressure",
    "TouchScreen/Finger9/Pressure",
];

const TOUCH_PHASE_PATHS: [&str; MAX_FINGERS] = [
    "TouchScreen/Finger0/Phase",
    "TouchScreen/Finger1/Phase",
    "TouchScreen/Finger2/Phase",
    "TouchScreen/Finger3/Phase",
    "TouchScreen/Finger4/Phase",
    "TouchScreen/Finger5/Phase",
    "TouchScreen/Finger6/Phase",
    "TouchScreen/Finger7/Phase",
    "TouchScreen/Finger8/Phase",
    "TouchScreen/Finger9/Phase",
];

fn emit_touch_control_events(
    slot: usize,
    kind: TouchKind,
    position: [f32; 2],
    pressure: Option<f32>,
    mut emit: impl FnMut(&'static str, ActionValue),
) {
    if kind != TouchKind::Canceled {
        emit(TOUCH_POSITION_PATHS[slot], ActionValue::Vector2(position));
        if let Some(pressure) = pressure {
            emit(TOUCH_PRESSURE_PATHS[slot], ActionValue::Axis(pressure));
        }
    }
    emit(
        TOUCH_PHASE_PATHS[slot],
        ActionValue::Axis(kind.phase_code()),
    );
}

/// Resolve the finger slot for a platform contact `id`, keeping the assignment
/// stable for the contact's lifetime. A new contact (`can_allocate`) claims the
/// lowest free slot; an existing contact returns its prior slot; a move or
/// release for a contact we never tracked — or a full slot table — yields
/// `None` and is dropped.
fn allocate_touch_slot<T: PartialEq + Copy>(
    slots: &mut [Option<T>],
    id: T,
    can_allocate: bool,
) -> Option<usize> {
    if let Some(slot) = slots.iter().position(|s| *s == Some(id)) {
        return Some(slot);
    }
    if can_allocate {
        if let Some(slot) = slots.iter().position(|s| s.is_none()) {
            slots[slot] = Some(id);
            return Some(slot);
        }
    }
    None
}

fn drain_window_commands_into_scratch(
    commands: &mut WindowCommands,
    scratch: &mut Vec<WindowCommand>,
) {
    scratch.clear();
    scratch.extend(commands.queue.drain(..));
}

struct AcaciaApp {
    app: App,
    windows: BTreeMap<AcaciaWindowId, Arc<Window>>,
    native_window_ids: HashMap<WinitWindowId, AcaciaWindowId>,
    surfaces: BTreeMap<AcaciaWindowId, Surface<'static>>,
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    event_proxy: EventLoopProxy<AcaciaEvent>,
    input_queue: Arc<Mutex<Vec<RawInputEvent>>>,
    window_command_scratch: Vec<WindowCommand>,
    #[cfg(not(target_arch = "wasm32"))]
    last_frame_start: Option<Instant>,
    /// Active when the `ACACIA_CAPTURE_*` env vars request a headless
    /// screenshot. Drives a CPU readback of the primary window's presented
    /// frame to a PNG, then exits. Native-only (the web path renders to a
    /// live canvas).
    #[cfg(not(target_arch = "wasm32"))]
    capture: Option<crate::capture::FrameCapture>,
    /// Maps each active platform touch contact id to a stable finger slot for
    /// the contact's lifetime. Native (iOS/Android) only; the web path keeps its
    /// own slot table inside the pointer-event listeners.
    #[cfg(not(target_arch = "wasm32"))]
    touch_slots: [Option<u64>; MAX_FINGERS],
    #[cfg(target_arch = "wasm32")]
    canvas: Option<web_sys::HtmlCanvasElement>,
    #[cfg(target_arch = "wasm32")]
    pending_primary_surface: Option<Surface<'static>>,
    #[cfg(target_arch = "wasm32")]
    web_input_bridge: Option<WebInputBridge>,
    #[cfg(target_arch = "wasm32")]
    web_frame_pump: Option<WebFramePump>,
    /// Armed once per `requestAnimationFrame` tick by [`WebFramePump`] and
    /// consumed at the top of [`AcaciaApp::redraw`] so a frame renders at most
    /// once even when several redraw requests collapse into the same frame.
    #[cfg(target_arch = "wasm32")]
    web_frame_gate: Rc<Cell<bool>>,
}

impl AcaciaApp {
    #[cfg(not(target_arch = "wasm32"))]
    fn new(
        app: App,
        input_queue: Arc<Mutex<Vec<RawInputEvent>>>,
        event_proxy: EventLoopProxy<AcaciaEvent>,
    ) -> Self {
        Self {
            app,
            windows: BTreeMap::new(),
            native_window_ids: HashMap::new(),
            surfaces: BTreeMap::new(),
            event_proxy,
            input_queue,
            window_command_scratch: Vec::new(),
            #[cfg(not(target_arch = "wasm32"))]
            last_frame_start: None,
            #[cfg(not(target_arch = "wasm32"))]
            capture: crate::capture::FrameCapture::from_env(),
            #[cfg(not(target_arch = "wasm32"))]
            touch_slots: [None; MAX_FINGERS],
            #[cfg(target_arch = "wasm32")]
            canvas: None,
            #[cfg(target_arch = "wasm32")]
            pending_primary_surface: None,
            #[cfg(target_arch = "wasm32")]
            web_input_bridge: None,
            #[cfg(target_arch = "wasm32")]
            web_frame_pump: None,
            #[cfg(target_arch = "wasm32")]
            web_frame_gate: Rc::new(Cell::new(false)),
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn new_with_canvas(
        app: App,
        input_queue: Arc<Mutex<Vec<RawInputEvent>>>,
        canvas: web_sys::HtmlCanvasElement,
        primary_surface: Surface<'static>,
        event_proxy: EventLoopProxy<AcaciaEvent>,
    ) -> Self {
        Self {
            app,
            windows: BTreeMap::new(),
            native_window_ids: HashMap::new(),
            surfaces: BTreeMap::new(),
            event_proxy,
            input_queue,
            window_command_scratch: Vec::new(),
            canvas: Some(canvas),
            pending_primary_surface: Some(primary_surface),
            web_input_bridge: None,
            web_frame_pump: None,
            web_frame_gate: Rc::new(Cell::new(false)),
        }
    }

    fn player_config(&self) -> PlayerConfig {
        self.app
            .world
            .get_resource::<PlayerConfig>()
            .cloned()
            .unwrap_or_default()
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn native_frame_interval(&self) -> Option<Duration> {
        let config = self.player_config();
        let vsync = self.primary_window_vsync().unwrap_or(config.vsync);
        native_frame_interval(
            config.target_frame_rate,
            vsync,
            self.primary_monitor_refresh_rate_millihertz(),
        )
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn native_frame_due(&self) -> bool {
        native_frame_due(
            self.last_frame_start,
            Instant::now(),
            self.native_frame_interval(),
        )
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn primary_window_vsync(&self) -> Option<bool> {
        self.app
            .world
            .get_resource::<Windows>()
            .and_then(|windows| windows.get(PRIMARY_WINDOW_ID))
            .map(|state| state.vsync)
            .or_else(|| {
                self.app
                    .world
                    .get_resource::<WindowState>()
                    .map(|state| state.vsync)
            })
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn primary_window_minimized(&self) -> bool {
        self.app
            .world
            .get_resource::<Windows>()
            .and_then(|windows| windows.get(PRIMARY_WINDOW_ID))
            .map(|state| state.minimized)
            .or_else(|| {
                self.app
                    .world
                    .get_resource::<WindowState>()
                    .map(|state| state.minimized)
            })
            .unwrap_or(false)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn primary_monitor_refresh_rate_millihertz(&self) -> Option<u32> {
        self.windows
            .get(&PRIMARY_WINDOW_ID)
            .and_then(|window| window.current_monitor())
            .and_then(|monitor| monitor.refresh_rate_millihertz())
            .filter(|refresh_rate| *refresh_rate > 0)
    }

    fn push_input(&self, control_path: String, value: ActionValue) {
        let event = RawInputEvent {
            device_id: DeviceId(0),
            control_path,
            value,
        };
        self.input_queue
            .lock()
            .expect("input queue lock poisoned")
            .push(event);
    }

    fn push_committed_text_input(&self, id: AcaciaWindowId, text: &str) {
        if id != PRIMARY_WINDOW_ID || !self.window_text_input_enabled(id) || !is_text_input(text) {
            return;
        }
        self.push_input(format!("TextInput/{text}"), ActionValue::None);
    }

    fn window_text_input_enabled(&self, id: AcaciaWindowId) -> bool {
        self.app
            .world
            .get_resource::<Windows>()
            .and_then(|windows| windows.get(id))
            .map(|state| state.text_input_enabled)
            .or_else(|| {
                (id == PRIMARY_WINDOW_ID)
                    .then(|| self.app.world.get_resource::<WindowState>())
                    .flatten()
                    .map(|state| state.text_input_enabled)
            })
            .unwrap_or(false)
    }

    fn ensure_window_resources(&mut self) {
        if self.app.world.get_resource::<WindowState>().is_none() {
            self.app.world.insert_resource(WindowState::default());
        }
        if self.app.world.get_resource::<Windows>().is_none() {
            let primary = self
                .app
                .world
                .get_resource::<WindowState>()
                .cloned()
                .unwrap_or_default();
            self.app
                .world
                .insert_resource(Windows::from_primary(primary));
        }
        if self.app.world.get_resource::<WindowEvents>().is_none() {
            self.app.world.insert_resource(WindowEvents::default());
        }
    }

    fn update_window_state(
        &mut self,
        id: AcaciaWindowId,
        mut update: impl FnMut(&mut WindowState),
    ) {
        self.ensure_window_resources();
        let primary = self
            .app
            .world
            .get_resource::<Windows>()
            .map(|windows| windows.primary)
            .unwrap_or(PRIMARY_WINDOW_ID);

        if let Some(windows) = self.app.world.get_resource_mut::<Windows>() {
            if windows.get(id).is_none() {
                windows.insert(WindowState::from_descriptor_for(
                    id,
                    &WindowDescriptor::default(),
                ));
            }
            if let Some(state) = windows.get_mut(id) {
                update(state);
            }
        }

        if id == primary {
            if self.app.world.get_resource::<WindowState>().is_none() {
                self.app.world.insert_resource(WindowState::default());
            }
            if let Some(state) = self.app.world.get_resource_mut::<WindowState>() {
                update(state);
            }
        }
    }

    fn push_window_event(&mut self, id: AcaciaWindowId, kind: WindowEventKind) {
        self.ensure_window_resources();
        if let Some(events) = self.app.world.get_resource_mut::<WindowEvents>() {
            events.push(id, kind);
        }
    }

    fn ensure_window_state_from_descriptor(
        &mut self,
        id: AcaciaWindowId,
        descriptor: &WindowDescriptor,
    ) {
        self.ensure_window_resources();
        if let Some(windows) = self.app.world.get_resource_mut::<Windows>() {
            if !windows.contains(id) {
                windows.insert(WindowState::from_descriptor_for(id, descriptor));
            }
        }
        if id == PRIMARY_WINDOW_ID && self.app.world.get_resource::<WindowState>().is_none() {
            self.app
                .world
                .insert_resource(WindowState::from_descriptor(descriptor));
        }
    }

    fn create_native_window(
        &mut self,
        event_loop: &ActiveEventLoop,
        id: AcaciaWindowId,
        descriptor: &WindowDescriptor,
    ) -> bool {
        if self.windows.contains_key(&id) {
            return true;
        }

        let fullscreen = match descriptor.fullscreen {
            FullscreenMode::Borderless => Some(Fullscreen::Borderless(None)),
            _ => None,
        };
        #[cfg(target_arch = "wasm32")]
        let config = self.player_config();

        // On mobile (iOS/Android) the platform sizes the window to the device
        // screen. Requesting an explicit inner size makes winit report the
        // requested logical size scaled by the device factor (e.g. 1920x1080
        // -> 5760x3240 at 3x) instead of the real drawable, which would
        // configure the render surface and camera aspect ratio for the wrong
        // resolution and diverge from the device-space coordinates that touch
        // events arrive in. Web only requests the configured size for the
        // explicit Project policy; Browser and Manual let the page or embed own
        // canvas CSS size.
        #[cfg_attr(any(target_os = "ios", target_os = "android"), allow(unused_mut))]
        let mut attrs = Window::default_attributes()
            .with_title(descriptor.title.clone())
            .with_resizable(descriptor.resizable)
            .with_fullscreen(fullscreen);

        #[cfg(all(
            not(any(target_os = "ios", target_os = "android")),
            not(target_arch = "wasm32")
        ))]
        {
            attrs = attrs.with_inner_size(LogicalSize::new(descriptor.width, descriptor.height));
        }
        #[cfg(target_arch = "wasm32")]
        if matches!(
            config.web_canvas_resize_policy,
            WebCanvasResizePolicy::Project
        ) {
            attrs = attrs.with_inner_size(LogicalSize::new(descriptor.width, descriptor.height));
        }

        #[cfg(target_arch = "wasm32")]
        let attrs = attrs.with_canvas(self.canvas.clone()).with_append(false);

        let window = match event_loop.create_window(attrs) {
            Ok(window) => Arc::new(window),
            Err(err) => {
                eprintln!("failed to create window: {err}");
                return false;
            }
        };

        #[cfg(target_arch = "wasm32")]
        let canvas_metrics = self
            .canvas
            .clone()
            .or_else(|| window.canvas())
            .map(|canvas| sync_canvas_backing_metrics(&canvas, &config));

        window.set_cursor_visible(descriptor.cursor_visible);
        let grab = match descriptor.cursor_grab {
            CursorLockMode::None => CursorGrabMode::None,
            CursorLockMode::Locked => CursorGrabMode::Locked,
            CursorLockMode::Confined => CursorGrabMode::Confined,
        };
        let _ = window.set_cursor_grab(grab);

        if id == PRIMARY_WINDOW_ID {
            // Make the launch window active so keyboard/click input works
            // immediately on platforms that separate hover tracking from focus.
            window.focus_window();
        }

        if let Some(gpu) = self.app.world.get_resource::<GpuDevice>() {
            #[cfg(not(target_arch = "wasm32"))]
            let size = window.inner_size();
            #[cfg(target_arch = "wasm32")]
            let size = canvas_metrics
                .map(|metrics| metrics.size)
                .unwrap_or_else(|| window.inner_size());
            let extra_usage = self.surface_extra_usage(id);
            #[cfg(target_arch = "wasm32")]
            let reused_primary_surface = if id == PRIMARY_WINDOW_ID {
                if let Some(mut surface) = self.pending_primary_surface.take() {
                    surface.resize(gpu, size.width.max(1), size.height.max(1));
                    self.surfaces.insert(id, surface);
                    true
                } else {
                    false
                }
            } else {
                false
            };
            #[cfg(not(target_arch = "wasm32"))]
            let reused_primary_surface = false;
            if !reused_primary_surface {
                match Surface::new_with_usage(
                    gpu,
                    window.clone(),
                    size.width.max(1),
                    size.height.max(1),
                    extra_usage,
                ) {
                    Ok(surface) => {
                        self.surfaces.insert(id, surface);
                    }
                    Err(e) => {
                        eprintln!("failed to create surface for window {}: {e}", id.0);
                    }
                }
            };
        }

        #[cfg(not(target_arch = "wasm32"))]
        let size = window.inner_size();
        #[cfg(target_arch = "wasm32")]
        let size = canvas_metrics
            .map(|metrics| metrics.size)
            .unwrap_or_else(|| window.inner_size());
        #[cfg(not(target_arch = "wasm32"))]
        let scale_factor = window.scale_factor();
        #[cfg(target_arch = "wasm32")]
        let scale_factor = canvas_metrics
            .map(|metrics| metrics.scale_factor)
            .unwrap_or_else(|| window.scale_factor());
        self.native_window_ids.insert(window.id(), id);
        self.windows.insert(id, window);
        self.update_window_state(id, |state| {
            state.width = size.width.max(1);
            state.height = size.height.max(1);
            state.scale_factor = scale_factor;
            state.title = descriptor.title.clone();
            state.fullscreen = descriptor.fullscreen;
            state.resizable = descriptor.resizable;
            state.vsync = descriptor.vsync;
            state.cursor_visible = descriptor.cursor_visible;
            state.cursor_grab = descriptor.cursor_grab;
            state.text_input_enabled = false;
        });
        true
    }

    fn remove_native_window(&mut self, id: AcaciaWindowId) {
        self.surfaces.remove(&id);
        if let Some(window) = self.windows.remove(&id) {
            self.native_window_ids.remove(&window.id());
        }
        self.remove_window_state(id);
    }

    fn remove_window_state(&mut self, id: AcaciaWindowId) {
        if let Some(windows) = self.app.world.get_resource_mut::<Windows>() {
            windows.remove(id);
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn request_web_redraw(&self) {
        if let Some(window) = self.windows.get(&PRIMARY_WINDOW_ID) {
            window.request_redraw();
        }
    }

    /// Extra surface texture-usage flags for the active render mode. Headless
    /// frame capture reads the primary window's presented texture back to the
    /// CPU, which requires `COPY_SRC`; every other surface stays present-only.
    #[cfg(not(target_arch = "wasm32"))]
    fn surface_extra_usage(&self, id: AcaciaWindowId) -> wgpu::TextureUsages {
        if id == PRIMARY_WINDOW_ID && self.capture.is_some() {
            wgpu::TextureUsages::COPY_SRC
        } else {
            wgpu::TextureUsages::empty()
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn surface_extra_usage(&self, _id: AcaciaWindowId) -> wgpu::TextureUsages {
        wgpu::TextureUsages::empty()
    }

    /// Rebuild the render surface for an existing window if it isn't already
    /// live. `create_native_window` builds the surface alongside the window on
    /// first launch; this is the mobile re-resume path, where the platform tore
    /// the surface down (dropped in `suspended`) but kept the window. A no-op
    /// when the surface already exists or the GPU/window aren't ready yet.
    fn ensure_surface_for(&mut self, id: AcaciaWindowId) {
        if self.surfaces.contains_key(&id) {
            return;
        }
        let Some(window) = self.windows.get(&id).cloned() else {
            return;
        };
        #[cfg(not(target_arch = "wasm32"))]
        let size = window.inner_size();
        #[cfg(target_arch = "wasm32")]
        let size = {
            let config = self.player_config();
            self.canvas
                .clone()
                .or_else(|| window.canvas())
                .map(|canvas| sync_canvas_backing_metrics(&canvas, &config).size)
                .unwrap_or_else(|| window.inner_size())
        };
        if let Some(gpu) = self.app.world.get_resource::<GpuDevice>() {
            let extra_usage = self.surface_extra_usage(id);
            match Surface::new_with_usage(
                gpu,
                window.clone(),
                size.width.max(1),
                size.height.max(1),
                extra_usage,
            ) {
                Ok(surface) => {
                    self.surfaces.insert(id, surface);
                }
                Err(e) => eprintln!("failed to create surface for window {}: {e}", id.0),
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn frame_target_size(&self) -> PhysicalSize<u32> {
        self.windows
            .get(&PRIMARY_WINDOW_ID)
            .map(|window| window.inner_size())
            .unwrap_or_default()
    }

    #[cfg(target_arch = "wasm32")]
    fn frame_target_size(&self) -> PhysicalSize<u32> {
        self.canvas
            .as_ref()
            .map(|canvas| PhysicalSize::new(canvas.width().max(1), canvas.height().max(1)))
            .unwrap_or_else(|| {
                self.windows
                    .get(&PRIMARY_WINDOW_ID)
                    .map(|window| window.inner_size())
                    .unwrap_or_default()
            })
    }

    #[cfg(target_arch = "wasm32")]
    fn sync_primary_canvas_backing_size(&mut self) {
        let Some(canvas) = self.canvas.clone().or_else(|| {
            self.windows
                .get(&PRIMARY_WINDOW_ID)
                .and_then(|window| window.canvas())
        }) else {
            return;
        };
        let config = self.player_config();
        let metrics = sync_canvas_backing_metrics(&canvas, &config);
        let width = metrics.size.width.max(1);
        let height = metrics.size.height.max(1);
        let scale_factor = metrics.scale_factor;
        let current_state = self
            .app
            .world
            .get_resource::<WindowState>()
            .map(|state| (state.width, state.height, state.scale_factor));

        if current_state.is_some_and(|(current_width, current_height, current_scale)| {
            current_width == width
                && current_height == height
                && (current_scale - scale_factor).abs() <= f64::EPSILON
        }) {
            return;
        }

        self.update_window_state(PRIMARY_WINDOW_ID, |state| {
            state.width = width;
            state.height = height;
            state.scale_factor = scale_factor;
            state.minimized = false;
            state.resized = true;
        });
        if let Some(gpu) = self.app.world.get_resource::<GpuDevice>() {
            if let Some(surface) = self.surfaces.get_mut(&PRIMARY_WINDOW_ID) {
                surface.resize(gpu, width, height);
            }
        }
        self.push_window_event(
            PRIMARY_WINDOW_ID,
            WindowEventKind::Resized { width, height },
        );
        self.push_window_event(PRIMARY_WINDOW_ID, WindowEventKind::Minimized(false));
    }

    fn redraw(&mut self, event_loop: &ActiveEventLoop) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            if !self.native_frame_due() {
                return;
            }
            self.last_frame_start = Some(Instant::now());
        }

        // On web the frame pump arms `web_frame_gate` once per animation frame and
        // emits both a `request_redraw()` and a user event; either may reach
        // `redraw()`, and `about_to_wait`/input handlers queue further redraws.
        // Consume the gate so the frame's work runs at most once per rAF tick.
        #[cfg(target_arch = "wasm32")]
        {
            if !self.web_frame_gate.replace(false) {
                return;
            }
        }

        let frame_delta = if let Some(time) = self.app.world.get_resource_mut::<Time>() {
            time.update();
            Some(time.delta_secs())
        } else {
            None
        };
        if let (Some(dt), Some(fs)) = (
            frame_delta,
            self.app.world.get_resource_mut::<FixedTimestep>(),
        ) {
            fs.delta_secs = dt;
        }

        if let Some(ws) = self.app.world.get_resource_mut::<WindowState>() {
            ws.resized = false;
        }
        if let Some(windows) = self.app.world.get_resource_mut::<Windows>() {
            for state in windows.states.values_mut() {
                state.resized = false;
            }
        }

        self.process_window_commands(event_loop);
        self.apply_cursor_state();

        #[cfg(target_arch = "wasm32")]
        self.sync_primary_canvas_backing_size();

        let acquired_frame = if let Some(surface) = self.surfaces.get(&PRIMARY_WINDOW_ID) {
            match surface.acquire() {
                Ok(frame) => {
                    let size = self.frame_target_size();
                    let width = size.width.max(1);
                    let height = size.height.max(1);
                    if let Some(textures) = self.app.world.get_resource_mut::<TextureStore>() {
                        let texture_handle = textures.import_external(
                            &frame.texture,
                            surface.format(),
                            Extent3d {
                                width,
                                height,
                                depth_or_array_layers: 1,
                            },
                            1,
                        );
                        self.app.world.insert_resource(FrameTarget::imported(
                            FrameTargetKind::Swapchain,
                            texture_handle,
                            width,
                            height,
                            surface.format(),
                        ));
                        self.app
                            .world
                            .insert_resource(CurrentRenderWindow(PRIMARY_WINDOW_ID));
                        Some((texture_handle, frame))
                    } else {
                        frame.present();
                        None
                    }
                }
                Err(err) => {
                    eprintln!("failed to acquire surface frame: {err}");
                    None
                }
            }
        } else {
            None
        };

        #[cfg(not(target_arch = "wasm32"))]
        self.app.update();

        #[cfg(target_arch = "wasm32")]
        if let Err(err) = self.app.update_guarded() {
            set_web_runtime_error(format!("Acacia runtime update failed: {}", err.message));
        }

        if let Some((texture_handle, frame)) = acquired_frame {
            if let Some(textures) = self.app.world.get_resource_mut::<TextureStore>() {
                let _ = textures.remove_imported(texture_handle);
            }
            self.app.world.remove_resource::<FrameTarget>();

            // Headless frame capture (native only): copy the freshly rendered
            // swapchain texture back to the CPU before presenting it, then
            // exit once the requested frame has been written.
            #[cfg(not(target_arch = "wasm32"))]
            let exit_after_capture = match (
                self.capture.as_mut(),
                self.app.world.get_resource::<GpuDevice>(),
            ) {
                (Some(capture), Some(gpu)) => capture.on_frame(gpu, &frame.texture),
                _ => false,
            };

            frame.present();

            #[cfg(not(target_arch = "wasm32"))]
            if exit_after_capture {
                event_loop.exit();
            }
        }

        #[cfg(target_arch = "wasm32")]
        if let Some(window) = self.windows.get(&PRIMARY_WINDOW_ID) {
            window.request_redraw();
        }
    }

    fn process_window_commands(&mut self, event_loop: &ActiveEventLoop) {
        let mut drained = std::mem::take(&mut self.window_command_scratch);
        {
            let Some(cmds) = self.app.world.get_resource_mut::<WindowCommands>() else {
                drained.clear();
                self.window_command_scratch = drained;
                return;
            };
            drain_window_commands_into_scratch(cmds, &mut drained);
        }

        for cmd in drained.drain(..) {
            match cmd {
                WindowCommand::Create { id, descriptor } => {
                    self.ensure_window_state_from_descriptor(id, &descriptor);
                    if !self.create_native_window(event_loop, id, &descriptor) {
                        self.remove_window_state(id);
                    }
                }
                WindowCommand::SetTitle { id, title } => {
                    if let Some(window) = self.windows.get(&id) {
                        window.set_title(&title);
                    }
                    self.update_window_state(id, |state| state.title = title.clone());
                }
                WindowCommand::SetSize { id, width, height } => {
                    let width = width.max(1);
                    let height = height.max(1);
                    if let Some(window) = self.windows.get(&id) {
                        let _ = window.request_inner_size(PhysicalSize::new(width, height));
                    }
                    self.update_window_state(id, |state| {
                        state.width = width;
                        state.height = height;
                        state.resized = true;
                    });
                }
                WindowCommand::SetFullscreen { id, mode } => {
                    if let Some(window) = self.windows.get(&id) {
                        let fullscreen = match mode {
                            FullscreenMode::Windowed => None,
                            FullscreenMode::Borderless => {
                                Some(Fullscreen::Borderless(window.current_monitor()))
                            }
                            FullscreenMode::Exclusive => None,
                        };
                        window.set_fullscreen(fullscreen);
                    }
                    self.update_window_state(id, |state| state.fullscreen = mode);
                }
                WindowCommand::SetResizable { id, resizable } => {
                    if let Some(window) = self.windows.get(&id) {
                        window.set_resizable(resizable);
                    }
                    self.update_window_state(id, |state| state.resizable = resizable);
                }
                WindowCommand::SetVsync { id, vsync } => {
                    if let Some(gpu) = self.app.world.get_resource::<GpuDevice>() {
                        if let Some(surface) = self.surfaces.get_mut(&id) {
                            surface.set_present_mode(gpu, vsync);
                        }
                    }
                    self.update_window_state(id, |state| state.vsync = vsync);
                }
                WindowCommand::SetCursorVisible { id, visible } => {
                    if let Some(window) = self.windows.get(&id) {
                        window.set_cursor_visible(visible);
                    }
                    self.update_window_state(id, |state| state.cursor_visible = visible);
                }
                WindowCommand::SetCursorGrab { id, mode } => {
                    if let Some(window) = self.windows.get(&id) {
                        let grab = match mode {
                            CursorLockMode::None => CursorGrabMode::None,
                            CursorLockMode::Locked => CursorGrabMode::Locked,
                            CursorLockMode::Confined => CursorGrabMode::Confined,
                        };
                        let _ = window.set_cursor_grab(grab);
                    }
                    self.update_window_state(id, |state| state.cursor_grab = mode);
                }
                WindowCommand::SetTextInputEnabled { id, enabled } => {
                    if let Some(window) = self.windows.get(&id) {
                        window.set_ime_allowed(enabled);
                    }
                    self.update_window_state(id, |state| state.text_input_enabled = enabled);
                }
                WindowCommand::RequestClose { id } => {
                    self.update_window_state(id, |state| state.close_requested = true);
                    if id == PRIMARY_WINDOW_ID {
                        event_loop.exit();
                    } else {
                        self.remove_native_window(id);
                    }
                }
            }
        }
        self.window_command_scratch = drained;
    }

    fn apply_cursor_state(&mut self) {
        let Some(window) = self.windows.get(&PRIMARY_WINDOW_ID) else {
            return;
        };
        let window = window.clone();

        let (lock_mode, visible) = {
            let Some(cursor) = self.app.world.get_resource_mut::<CursorState>() else {
                return;
            };
            if !cursor.dirty {
                return;
            }
            cursor.dirty = false;
            (cursor.lock_mode, cursor.visible)
        };

        let grab = match lock_mode {
            InputCursorLockMode::None => CursorGrabMode::None,
            InputCursorLockMode::Locked => CursorGrabMode::Locked,
            InputCursorLockMode::Confined => CursorGrabMode::Confined,
        };
        let _ = window.set_cursor_grab(grab);
        window.set_cursor_visible(visible);

        self.update_window_state(PRIMARY_WINDOW_ID, |state| {
            state.cursor_visible = visible;
            state.cursor_grab = match lock_mode {
                InputCursorLockMode::None => CursorLockMode::None,
                InputCursorLockMode::Locked => CursorLockMode::Locked,
                InputCursorLockMode::Confined => CursorLockMode::Confined,
            };
        });
    }

    fn render_secondary_window(&mut self, id: AcaciaWindowId) {
        let Some(gpu) = self.app.world.get_resource::<GpuDevice>() else {
            return;
        };
        let Some(surface) = self.surfaces.get(&id) else {
            return;
        };

        let frame = match surface.acquire() {
            Ok(frame) => frame,
            Err(err) => {
                eprintln!("failed to acquire surface frame for window {}: {err}", id.0);
                return;
            }
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = gpu
            .device()
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("acacia_secondary_window_clear"),
            });
        {
            let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("acacia_secondary_window_clear"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(secondary_window_clear_color(id)),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                ..Default::default()
            });
        }
        gpu.submit(encoder.finish());
        frame.present();
    }
}

fn secondary_window_clear_color(id: AcaciaWindowId) -> wgpu::Color {
    const COLORS: [wgpu::Color; 4] = [
        wgpu::Color {
            r: 0.05,
            g: 0.16,
            b: 0.32,
            a: 1.0,
        },
        wgpu::Color {
            r: 0.18,
            g: 0.09,
            b: 0.26,
            a: 1.0,
        },
        wgpu::Color {
            r: 0.10,
            g: 0.24,
            b: 0.18,
            a: 1.0,
        },
        wgpu::Color {
            r: 0.28,
            g: 0.20,
            b: 0.06,
            a: 1.0,
        },
    ];
    let index = id.0.saturating_sub(1) as usize % COLORS.len();
    COLORS[index]
}

impl ApplicationHandler<AcaciaEvent> for AcaciaApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.windows.contains_key(&PRIMARY_WINDOW_ID) {
            // Re-resume after a suspend (mobile): the window survives but its
            // render surface was torn down by the platform and dropped in
            // `suspended`. Recreate the surface from the same window; the rest of
            // the one-time setup below has already run. Desktop never re-enters
            // here — `resumed` fires once at launch.
            self.ensure_surface_for(PRIMARY_WINDOW_ID);
            self.update_window_state(PRIMARY_WINDOW_ID, |state| {
                state.focused = true;
                state.resized = true;
            });
            if let Some(window) = self.windows.get(&PRIMARY_WINDOW_ID) {
                window.request_redraw();
            }
            return;
        }

        let config = self.player_config();
        let title = self
            .app
            .world
            .get_resource::<WindowState>()
            .map(|state| state.title.clone())
            .unwrap_or_else(|| "Acacia".to_string());
        let descriptor = WindowDescriptor {
            title,
            width: config.default_width,
            height: config.default_height,
            resizable: config.resizable,
            fullscreen: config.fullscreen_mode,
            vsync: config.vsync,
            cursor_visible: config.default_cursor_visible,
            cursor_grab: config.default_cursor_lock_mode,
        };

        self.ensure_window_state_from_descriptor(PRIMARY_WINDOW_ID, &descriptor);
        if !self.create_native_window(event_loop, PRIMARY_WINDOW_ID, &descriptor) {
            event_loop.exit();
        }

        // Install the browser input bridge and rAF frame pump against the
        // freshly-created primary window/canvas. The native window factory above
        // keeps `self.canvas` populated (clone, not take), so the listeners and
        // frame-target sizing can keep reading it.
        #[cfg(target_arch = "wasm32")]
        if let Some(window) = self.windows.get(&PRIMARY_WINDOW_ID).cloned() {
            if let Some(canvas) = self.canvas.clone() {
                self.web_input_bridge = Some(WebInputBridge::install(
                    &canvas,
                    self.input_queue.clone(),
                    window.clone(),
                ));
            }
            self.web_frame_pump = Some(WebFramePump::start(
                window.clone(),
                self.event_proxy.clone(),
                self.web_frame_gate.clone(),
            ));
            window.request_redraw();
        }
    }

    fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
        // Mobile: the platform invalidates the render surface when the app is
        // backgrounded, and presenting to it afterward is undefined. Drop it so
        // the no-surface branch of `redraw` runs harmlessly until `resumed`
        // rebuilds it from the same window. Never delivered on desktop.
        self.surfaces.remove(&PRIMARY_WINDOW_ID);
        self.update_window_state(PRIMARY_WINDOW_ID, |state| state.focused = false);
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WinitWindowId,
        event: WindowEvent,
    ) {
        let Some(id) = self.native_window_ids.get(&window_id).copied() else {
            return;
        };

        match event {
            WindowEvent::Resized(size) if size.width > 0 && size.height > 0 => {
                #[cfg(target_arch = "wasm32")]
                let (size, scale_factor) = {
                    let config = self.player_config();
                    self.canvas
                        .clone()
                        .or_else(|| self.windows.get(&id).and_then(|window| window.canvas()))
                        .map(|canvas| {
                            let metrics = sync_canvas_backing_metrics(&canvas, &config);
                            (metrics.size, metrics.scale_factor)
                        })
                        .unwrap_or_else(|| {
                            let scale = self
                                .windows
                                .get(&id)
                                .map(|window| window.scale_factor())
                                .unwrap_or(1.0);
                            (size, scale)
                        })
                };

                self.update_window_state(id, |ws| {
                    ws.width = size.width;
                    ws.height = size.height;
                    #[cfg(target_arch = "wasm32")]
                    {
                        ws.scale_factor = scale_factor;
                    }
                    ws.minimized = false;
                    ws.resized = true;
                });
                if let Some(gpu) = self.app.world.get_resource::<GpuDevice>() {
                    if let Some(surface) = self.surfaces.get_mut(&id) {
                        surface.resize(gpu, size.width, size.height);
                    }
                }
                self.push_window_event(
                    id,
                    WindowEventKind::Resized {
                        width: size.width,
                        height: size.height,
                    },
                );
                self.push_window_event(id, WindowEventKind::Minimized(false));
            }

            WindowEvent::Resized(_) => {
                self.update_window_state(id, |ws| {
                    ws.minimized = true;
                    ws.resized = true;
                });
                self.push_window_event(id, WindowEventKind::Minimized(true));
            }

            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                #[cfg(not(target_arch = "wasm32"))]
                let size = self
                    .windows
                    .get(&id)
                    .map(|window| window.inner_size())
                    .unwrap_or_else(|| PhysicalSize::new(1, 1));
                #[cfg(target_arch = "wasm32")]
                let (size, scale_factor) = {
                    let config = self.player_config();
                    self.canvas
                        .clone()
                        .or_else(|| self.windows.get(&id).and_then(|window| window.canvas()))
                        .map(|canvas| {
                            let metrics = sync_canvas_backing_metrics(&canvas, &config);
                            (metrics.size, metrics.scale_factor)
                        })
                        .or_else(|| {
                            self.windows
                                .get(&id)
                                .map(|window| (window.inner_size(), scale_factor))
                        })
                        .unwrap_or_else(|| (PhysicalSize::new(1, 1), scale_factor))
                };

                self.update_window_state(id, |ws| {
                    ws.width = size.width.max(1);
                    ws.height = size.height.max(1);
                    ws.scale_factor = scale_factor;
                    ws.minimized = false;
                    ws.resized = true;
                });
                self.push_window_event(
                    id,
                    WindowEventKind::Resized {
                        width: size.width.max(1),
                        height: size.height.max(1),
                    },
                );
            }

            WindowEvent::CloseRequested => {
                self.update_window_state(id, |ws| {
                    ws.close_requested = true;
                });
                self.push_window_event(id, WindowEventKind::CloseRequested);
                if id == PRIMARY_WINDOW_ID {
                    event_loop.exit();
                } else {
                    self.remove_native_window(id);
                }
            }

            WindowEvent::Focused(focused) => {
                self.update_window_state(id, |ws| {
                    ws.focused = focused;
                });
                self.push_window_event(id, WindowEventKind::Focused(focused));
            }

            WindowEvent::KeyboardInput { event, .. } => {
                if event.state == ElementState::Pressed {
                    if let Some(text) = event.text.as_ref() {
                        self.push_committed_text_input(id, text.as_str());
                    }
                }
                if let PhysicalKey::Code(key_code) = event.physical_key {
                    let name = keycode_to_control_name(key_code);
                    if name != "Unknown" {
                        let control_path = format!("Keyboard/{name}");
                        let pressed = event.state == ElementState::Pressed;
                        self.push_window_event(
                            id,
                            WindowEventKind::KeyboardInput {
                                control_path: control_path.clone(),
                                pressed,
                            },
                        );
                        if id == PRIMARY_WINDOW_ID {
                            self.push_input(control_path, ActionValue::Bool(pressed));
                        }
                        #[cfg(target_arch = "wasm32")]
                        self.request_web_redraw();
                    }
                }
            }

            WindowEvent::Ime(Ime::Commit(text)) => {
                self.push_committed_text_input(id, &text);
            }

            WindowEvent::MouseInput { button, state, .. } => {
                let pressed = state == ElementState::Pressed;
                let window_button = match button {
                    WinitMouseButton::Left => WindowMouseButton::Left,
                    WinitMouseButton::Right => WindowMouseButton::Right,
                    WinitMouseButton::Middle => WindowMouseButton::Middle,
                    _ => WindowMouseButton::Other,
                };
                self.push_window_event(
                    id,
                    WindowEventKind::MouseInput {
                        button: window_button,
                        pressed,
                    },
                );
                if id == PRIMARY_WINDOW_ID {
                    let name = match button {
                        WinitMouseButton::Left => "LeftButton",
                        WinitMouseButton::Right => "RightButton",
                        WinitMouseButton::Middle => "MiddleButton",
                        _ => return,
                    };
                    self.push_input(format!("Mouse/{name}"), ActionValue::Bool(pressed));
                }
                #[cfg(target_arch = "wasm32")]
                self.request_web_redraw();
            }

            WindowEvent::CursorMoved { position, .. } => {
                let x = position.x as f32;
                let y = position.y as f32;
                self.push_window_event(id, WindowEventKind::CursorMoved { x, y });
                if id == PRIMARY_WINDOW_ID {
                    self.push_input("Mouse/Position".to_string(), ActionValue::Vector2([x, y]));
                }
                #[cfg(target_arch = "wasm32")]
                self.request_web_redraw();
            }

            WindowEvent::MouseWheel { delta, .. } => {
                let (delta_x, delta_y) = match delta {
                    winit::event::MouseScrollDelta::LineDelta(x, y) => (x, y),
                    winit::event::MouseScrollDelta::PixelDelta(pos) => (pos.x as f32, pos.y as f32),
                };
                self.push_window_event(id, WindowEventKind::MouseWheel { delta_x, delta_y });
                if id == PRIMARY_WINDOW_ID {
                    self.push_input(
                        "Mouse/ScrollWheel".to_string(),
                        ActionValue::Vector2([delta_x, delta_y]),
                    );
                }
                #[cfg(target_arch = "wasm32")]
                self.request_web_redraw();
            }

            // Native touch (iOS/Android). The web build routes touch through the
            // canvas pointer listeners in `WebInputBridge` instead, so this arm
            // is compiled out there to avoid double-reporting the same contact.
            #[cfg(not(target_arch = "wasm32"))]
            WindowEvent::Touch(touch) => {
                let kind = match touch.phase {
                    winit::event::TouchPhase::Started => TouchKind::Began,
                    winit::event::TouchPhase::Moved => TouchKind::Moved,
                    winit::event::TouchPhase::Ended => TouchKind::Ended,
                    winit::event::TouchPhase::Cancelled => TouchKind::Canceled,
                };
                let Some(slot) =
                    allocate_touch_slot(&mut self.touch_slots, touch.id, kind == TouchKind::Began)
                else {
                    return;
                };
                let position = [touch.location.x as f32, touch.location.y as f32];
                let pressure = touch.force.map(|force| force.normalized() as f32);
                emit_touch_control_events(slot, kind, position, pressure, |control_path, value| {
                    self.push_input(control_path.to_string(), value);
                });
                if kind.is_terminal() {
                    self.touch_slots[slot] = None;
                }
            }

            WindowEvent::RedrawRequested if id == PRIMARY_WINDOW_ID => {
                self.redraw(event_loop);
            }

            WindowEvent::RedrawRequested => {
                self.render_secondary_window(id);
            }

            _ => {}
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: AcaciaEvent) {
        match event {
            AcaciaEvent::Redraw => self.redraw(event_loop),
        }
    }

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            if self.primary_window_minimized() {
                _event_loop.set_control_flow(winit::event_loop::ControlFlow::Wait);
                return;
            }

            if let Some(target) = self.native_frame_interval() {
                if let Some(last_frame_start) = self.last_frame_start {
                    let elapsed = last_frame_start.elapsed();
                    if elapsed < target {
                        _event_loop.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(
                            Instant::now() + (target - elapsed),
                        ));
                        return;
                    }
                }
                _event_loop.set_control_flow(winit::event_loop::ControlFlow::Wait);
            } else {
                _event_loop.set_control_flow(winit::event_loop::ControlFlow::Poll);
            }
        }

        for window in self.windows.values() {
            window.request_redraw();
        }
    }
}

/// Runs the winit event loop. Takes ownership of the App.
#[cfg(not(target_arch = "wasm32"))]
pub fn run(app: App) -> Result<(), WinitError> {
    let event_loop = EventLoop::<AcaciaEvent>::with_user_event().build()?;
    run_with_event_loop(app, event_loop)
}

#[cfg(target_arch = "wasm32")]
pub fn run_web(
    app: App,
    canvas: web_sys::HtmlCanvasElement,
    primary_surface: Surface<'static>,
) -> Result<(), WinitError> {
    let event_loop = EventLoop::<AcaciaEvent>::with_user_event().build()?;
    run_with_event_loop_and_canvas(app, event_loop, canvas, primary_surface)
}

#[cfg(target_os = "android")]
pub fn run_android(app: App, android_app: AndroidApp) -> Result<(), WinitError> {
    let event_loop = EventLoop::<AcaciaEvent>::with_user_event()
        .with_android_app(android_app)
        .build()?;
    run_with_event_loop(app, event_loop)
}

/// Name of the asset-extraction manifest emitted into the APK `assets/` root by
/// the bundler. Must match `acacia-cli`'s `ANDROID_ASSET_MANIFEST`.
#[cfg(target_os = "android")]
const ANDROID_ASSET_MANIFEST: &str = "acacia_asset_manifest.txt";

/// Extract the APK-bundled assets listed in the generated manifest into the
/// app's internal storage, then point `ACACIA_DATA_DIR` at the extracted
/// `data` directory so the runtime's data discovery and managed-script loading
/// resolve exactly as they do on desktop.
///
/// `AAssetManager` cannot recursively enumerate asset directories, so the
/// bundler writes an explicit file list (`acacia_asset_manifest.txt`) that we
/// replay here. Returns the extracted data directory, or `None` when there is
/// no internal storage path or no manifest (e.g. an assetless project).
#[cfg(target_os = "android")]
pub fn prepare_android_assets(android_app: &AndroidApp) -> Option<std::path::PathBuf> {
    use std::ffi::CString;

    let base = android_app.internal_data_path()?;
    let manager = android_app.asset_manager();

    let manifest_cstr = CString::new(ANDROID_ASSET_MANIFEST).ok()?;
    let manifest = {
        let mut asset = manager.open(&manifest_cstr)?;
        match asset.buffer() {
            Ok(bytes) => String::from_utf8_lossy(bytes).into_owned(),
            Err(err) => {
                tracing::error!("failed to read Android asset manifest: {err}");
                return None;
            }
        }
    };

    let mut extracted = 0usize;
    for rel in manifest
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
    {
        let Ok(rel_cstr) = CString::new(rel) else {
            continue;
        };
        let Some(mut asset) = manager.open(&rel_cstr) else {
            tracing::warn!("Android asset listed in manifest but missing from APK: {rel}");
            continue;
        };
        let bytes = match asset.buffer() {
            Ok(bytes) => bytes,
            Err(err) => {
                tracing::warn!("failed to read Android asset {rel}: {err}");
                continue;
            }
        };
        let dest = base.join(rel);
        if let Some(parent) = dest.parent() {
            if let Err(err) = std::fs::create_dir_all(parent) {
                tracing::warn!("failed to create directory for Android asset {rel}: {err}");
                continue;
            }
        }
        if let Err(err) = std::fs::write(&dest, bytes) {
            tracing::warn!("failed to write Android asset {rel}: {err}");
            continue;
        }
        extracted += 1;
    }

    tracing::info!(
        "extracted {extracted} Android asset(s) into {}",
        base.display()
    );

    let data_dir = base.join("data");
    std::env::set_var("ACACIA_DATA_DIR", &data_dir);
    Some(data_dir)
}

fn prepare_app(mut app: App) -> (App, Arc<Mutex<Vec<RawInputEvent>>>) {
    let input_queue = Arc::new(Mutex::new(Vec::<RawInputEvent>::new()));

    if let Some(input) = app.world.get_resource_mut::<InputResource>() {
        // Add — don't replace — so the gamepad provider that `InputPlugin`
        // registered (gilrs, on by default) survives. `set_provider` clears the
        // whole registry, which silently dropped controller support.
        input.add_provider(Box::new(WinitInputProvider::new(input_queue.clone())));
    }

    app.schedule.initialize(&mut app.world);

    (app, input_queue)
}

#[cfg(not(target_arch = "wasm32"))]
fn run_with_event_loop(app: App, event_loop: EventLoop<AcaciaEvent>) -> Result<(), WinitError> {
    let (app, input_queue) = prepare_app(app);
    let event_proxy = event_loop.create_proxy();
    event_loop.set_control_flow(winit::event_loop::ControlFlow::Wait);

    let mut acacia_app = AcaciaApp::new(app, input_queue, event_proxy);
    event_loop.run_app(&mut acacia_app)?;
    Ok(())
}

#[cfg(target_arch = "wasm32")]
fn run_with_event_loop_and_canvas(
    app: App,
    event_loop: EventLoop<AcaciaEvent>,
    canvas: web_sys::HtmlCanvasElement,
    primary_surface: Surface<'static>,
) -> Result<(), WinitError> {
    let (app, input_queue) = prepare_app(app);
    let event_proxy = event_loop.create_proxy();
    event_loop.set_control_flow(winit::event_loop::ControlFlow::Poll);

    let acacia_app =
        AcaciaApp::new_with_canvas(app, input_queue, canvas, primary_surface, event_proxy);
    event_loop.spawn_app(acacia_app);
    Ok(())
}

#[cfg(target_arch = "wasm32")]
fn sync_canvas_backing_metrics(
    canvas: &web_sys::HtmlCanvasElement,
    config: &PlayerConfig,
) -> WebCanvasMetrics {
    let fallback_width = canvas.width().max(1);
    let fallback_height = canvas.height().max(1);
    let fallback_size = PhysicalSize::new(fallback_width, fallback_height);
    let rect = canvas.get_bounding_client_rect();
    let rect_css_width = positive_f64(rect.width());
    let rect_css_height = positive_f64(rect.height());

    if matches!(
        config.web_canvas_resize_policy,
        WebCanvasResizePolicy::Manual
    ) {
        return WebCanvasMetrics {
            size: fallback_size,
            scale_factor: canvas_scale_factor_from_extents(
                rect_css_width,
                rect_css_height,
                fallback_width,
                fallback_height,
            )
            .unwrap_or(1.0),
        };
    }

    let Some(window) = web_sys::window() else {
        return WebCanvasMetrics {
            size: fallback_size,
            scale_factor: canvas_scale_factor_from_extents(
                rect_css_width,
                rect_css_height,
                fallback_width,
                fallback_height,
            )
            .unwrap_or(1.0),
        };
    };

    let css_width = rect_css_width
        .or_else(|| {
            window
                .inner_width()
                .ok()
                .and_then(|value| value.as_f64())
                .filter(|value| *value > 0.0)
        })
        .unwrap_or(fallback_width as f64);
    let css_height = positive_f64(rect.height())
        .or_else(|| {
            window
                .inner_height()
                .ok()
                .and_then(|value| value.as_f64())
                .filter(|value| *value > 0.0)
        })
        .unwrap_or(fallback_height as f64);
    let scale = web_render_scale(&window, config);
    let size = physical_canvas_size(css_width, css_height, scale);
    let width = size.width;
    let height = size.height;

    if canvas.width() != width {
        canvas.set_width(width);
    }
    if canvas.height() != height {
        canvas.set_height(height);
    }

    WebCanvasMetrics {
        size,
        scale_factor: canvas_scale_factor_from_extents(
            Some(css_width),
            Some(css_height),
            width,
            height,
        )
        .unwrap_or(scale),
    }
}

#[cfg(any(target_arch = "wasm32", test))]
fn positive_f64(value: f64) -> Option<f64> {
    value
        .is_finite()
        .then_some(value)
        .filter(|value| *value > 0.0)
}

#[cfg(target_arch = "wasm32")]
fn web_render_scale(window: &web_sys::Window, config: &PlayerConfig) -> f64 {
    let scale = web_render_scale_from_values(
        config.web_render_scale_mode,
        config.web_fixed_render_scale,
        config.web_max_render_scale,
        window.device_pixel_ratio(),
    );
    assert!(
        scale.is_finite() && scale > 0.0,
        "PlayerConfig web render scale must be a positive finite number"
    );
    scale
}

#[cfg(any(target_arch = "wasm32", test))]
fn web_render_scale_from_values(
    mode: WebRenderScaleMode,
    fixed_scale: f64,
    max_scale: f64,
    device_pixel_ratio: f64,
) -> f64 {
    let dpr = device_pixel_ratio.max(1.0);
    match mode {
        WebRenderScaleMode::DevicePixelRatio => dpr,
        WebRenderScaleMode::Fixed => fixed_scale,
        WebRenderScaleMode::Capped => dpr.min(max_scale),
    }
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn native_frame_interval(
    target_frame_rate: i32,
    vsync: bool,
    refresh_rate_millihertz: Option<u32>,
) -> Option<Duration> {
    if target_frame_rate > 0 {
        return Some(Duration::from_secs_f64(1.0 / target_frame_rate as f64));
    }
    if vsync {
        let refresh_rate_millihertz = refresh_rate_millihertz.unwrap_or(60_000);
        return Some(Duration::from_secs_f64(
            1000.0 / refresh_rate_millihertz as f64,
        ));
    }
    None
}

#[cfg(not(target_arch = "wasm32"))]
fn native_frame_due(
    last_frame_start: Option<Instant>,
    now: Instant,
    interval: Option<Duration>,
) -> bool {
    let Some(interval) = interval else {
        return true;
    };
    let Some(last_frame_start) = last_frame_start else {
        return true;
    };
    now.duration_since(last_frame_start) >= interval
}

#[cfg(any(target_arch = "wasm32", test))]
fn physical_canvas_extent(css_extent: f64, scale: f64) -> u32 {
    (css_extent * scale).round().clamp(1.0, u32::MAX as f64) as u32
}

#[cfg(any(target_arch = "wasm32", test))]
fn physical_canvas_size(css_width: f64, css_height: f64, scale: f64) -> PhysicalSize<u32> {
    PhysicalSize::new(
        physical_canvas_extent(css_width, scale),
        physical_canvas_extent(css_height, scale),
    )
}

#[cfg(any(target_arch = "wasm32", test))]
fn canvas_scale_factor_from_extents(
    css_width: Option<f64>,
    css_height: Option<f64>,
    backing_width: u32,
    backing_height: u32,
) -> Option<f64> {
    let width_scale = css_width
        .and_then(positive_f64)
        .map(|width| f64::from(backing_width.max(1)) / width);
    let height_scale = css_height
        .and_then(positive_f64)
        .map(|height| f64::from(backing_height.max(1)) / height);
    let scale = match (width_scale, height_scale) {
        (Some(width), Some(height)) => Some((width + height) * 0.5),
        (Some(width), None) => Some(width),
        (None, Some(height)) => Some(height),
        (None, None) => None,
    }?;
    (scale.is_finite() && scale > 0.0).then_some(scale)
}

fn is_text_input(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|ch| !ch.is_control())
}

fn keycode_to_control_name(key: KeyCode) -> &'static str {
    match key {
        KeyCode::KeyA => "A",
        KeyCode::KeyB => "B",
        KeyCode::KeyC => "C",
        KeyCode::KeyD => "D",
        KeyCode::KeyE => "E",
        KeyCode::KeyF => "F",
        KeyCode::KeyG => "G",
        KeyCode::KeyH => "H",
        KeyCode::KeyI => "I",
        KeyCode::KeyJ => "J",
        KeyCode::KeyK => "K",
        KeyCode::KeyL => "L",
        KeyCode::KeyM => "M",
        KeyCode::KeyN => "N",
        KeyCode::KeyO => "O",
        KeyCode::KeyP => "P",
        KeyCode::KeyQ => "Q",
        KeyCode::KeyR => "R",
        KeyCode::KeyS => "S",
        KeyCode::KeyT => "T",
        KeyCode::KeyU => "U",
        KeyCode::KeyV => "V",
        KeyCode::KeyW => "W",
        KeyCode::KeyX => "X",
        KeyCode::KeyY => "Y",
        KeyCode::KeyZ => "Z",
        KeyCode::Digit0 => "Alpha0",
        KeyCode::Digit1 => "Alpha1",
        KeyCode::Digit2 => "Alpha2",
        KeyCode::Digit3 => "Alpha3",
        KeyCode::Digit4 => "Alpha4",
        KeyCode::Digit5 => "Alpha5",
        KeyCode::Digit6 => "Alpha6",
        KeyCode::Digit7 => "Alpha7",
        KeyCode::Digit8 => "Alpha8",
        KeyCode::Digit9 => "Alpha9",
        KeyCode::Space => "Space",
        KeyCode::Enter => "Enter",
        KeyCode::Escape => "Escape",
        KeyCode::Backspace => "Backspace",
        KeyCode::Tab => "Tab",
        KeyCode::ShiftLeft => "LeftShift",
        KeyCode::ShiftRight => "RightShift",
        KeyCode::ControlLeft => "LeftCtrl",
        KeyCode::ControlRight => "RightCtrl",
        KeyCode::AltLeft => "LeftAlt",
        KeyCode::AltRight => "RightAlt",
        KeyCode::ArrowUp => "ArrowUp",
        KeyCode::ArrowDown => "ArrowDown",
        KeyCode::ArrowLeft => "ArrowLeft",
        KeyCode::ArrowRight => "ArrowRight",
        KeyCode::F1 => "F1",
        KeyCode::F2 => "F2",
        KeyCode::F3 => "F3",
        KeyCode::F4 => "F4",
        KeyCode::F5 => "F5",
        KeyCode::F6 => "F6",
        KeyCode::F7 => "F7",
        KeyCode::F8 => "F8",
        KeyCode::F9 => "F9",
        KeyCode::F10 => "F10",
        KeyCode::F11 => "F11",
        KeyCode::F12 => "F12",
        KeyCode::Delete => "Delete",
        KeyCode::Home => "Home",
        KeyCode::End => "End",
        KeyCode::PageUp => "PageUp",
        KeyCode::PageDown => "PageDown",
        KeyCode::Insert => "Insert",
        KeyCode::CapsLock => "CapsLock",
        KeyCode::Comma => "Comma",
        KeyCode::Period => "Period",
        KeyCode::Slash => "Slash",
        KeyCode::Semicolon => "Semicolon",
        KeyCode::Quote => "Quote",
        KeyCode::BracketLeft => "LeftBracket",
        KeyCode::BracketRight => "RightBracket",
        KeyCode::Backslash => "Backslash",
        KeyCode::Minus => "Minus",
        KeyCode::Equal => "Equals",
        KeyCode::Backquote => "BackQuote",
        _ => "Unknown",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(events: &[(String, ActionValue)]) -> Vec<&str> {
        events.iter().map(|(p, _)| p.as_str()).collect()
    }

    fn collect_touch_control_events(
        slot: usize,
        kind: TouchKind,
        position: [f32; 2],
        pressure: Option<f32>,
    ) -> Vec<(String, ActionValue)> {
        let mut events = Vec::with_capacity(3);
        emit_touch_control_events(slot, kind, position, pressure, |path, value| {
            events.push((path.to_string(), value));
        });
        events
    }

    #[test]
    fn touch_phase_codes_match_input_plugin_decoding() {
        // The input plugin decodes 1=Began, 2=Moved, 4=Ended, 5=Canceled.
        assert_eq!(TouchKind::Began.phase_code(), 1.0);
        assert_eq!(TouchKind::Moved.phase_code(), 2.0);
        assert_eq!(TouchKind::Ended.phase_code(), 4.0);
        assert_eq!(TouchKind::Canceled.phase_code(), 5.0);
    }

    #[test]
    fn began_reports_position_pressure_and_phase() {
        let events = collect_touch_control_events(0, TouchKind::Began, [12.0, 34.0], Some(0.5));
        assert_eq!(
            paths(&events),
            [
                "TouchScreen/Finger0/Position",
                "TouchScreen/Finger0/Pressure",
                "TouchScreen/Finger0/Phase",
            ]
        );
        assert!(matches!(events[0].1, ActionValue::Vector2([12.0, 34.0])));
        assert!(matches!(events[1].1, ActionValue::Axis(0.5)));
        assert!(matches!(events[2].1, ActionValue::Axis(1.0)));
    }

    #[test]
    fn moved_without_force_skips_pressure() {
        let events = collect_touch_control_events(3, TouchKind::Moved, [1.0, 2.0], None);
        assert_eq!(
            paths(&events),
            ["TouchScreen/Finger3/Position", "TouchScreen/Finger3/Phase"]
        );
        assert!(matches!(events[1].1, ActionValue::Axis(2.0)));
    }

    #[test]
    fn canceled_reports_phase_only() {
        // A canceled contact's location is meaningless, so only the phase is
        // reported; the engine retires the finger on the next frame.
        let events = collect_touch_control_events(1, TouchKind::Canceled, [9.0, 9.0], Some(1.0));
        assert_eq!(paths(&events), ["TouchScreen/Finger1/Phase"]);
        assert!(matches!(events[0].1, ActionValue::Axis(5.0)));
    }

    #[test]
    fn slot_assignment_is_stable_across_a_contact_lifetime() {
        let mut slots: [Option<u64>; MAX_FINGERS] = [None; MAX_FINGERS];
        // A new contact claims slot 0 and keeps it for moves/release lookups.
        assert_eq!(allocate_touch_slot(&mut slots, 7, true), Some(0));
        assert_eq!(allocate_touch_slot(&mut slots, 7, false), Some(0));
        // A second simultaneous contact takes the next free slot.
        assert_eq!(allocate_touch_slot(&mut slots, 9, true), Some(1));
        // Freeing slot 0 lets the lowest-index slot be reused by a later contact.
        slots[0] = None;
        assert_eq!(allocate_touch_slot(&mut slots, 42, true), Some(0));
    }

    #[test]
    fn untracked_contact_without_allocation_is_dropped() {
        let mut slots: [Option<u64>; MAX_FINGERS] = [None; MAX_FINGERS];
        // A move/release for a contact we never saw begin must not allocate.
        assert_eq!(allocate_touch_slot(&mut slots, 5, false), None);
        assert!(slots.iter().all(Option::is_none));
    }

    #[test]
    fn slot_table_exhaustion_drops_extra_contacts() {
        let mut slots: [Option<u64>; MAX_FINGERS] = [None; MAX_FINGERS];
        for id in 0..MAX_FINGERS as u64 {
            assert!(allocate_touch_slot(&mut slots, id, true).is_some());
        }
        // No free slot remains for an 11th simultaneous contact.
        assert_eq!(allocate_touch_slot(&mut slots, 999, true), None);
    }

    #[test]
    fn window_command_drain_reuses_scratch_capacity() {
        let mut commands = WindowCommands::default();
        commands.set_title("first");
        commands.set_size(640, 360);

        let mut scratch = Vec::with_capacity(8);
        let initial_capacity = scratch.capacity();
        drain_window_commands_into_scratch(&mut commands, &mut scratch);

        assert_eq!(commands.queue.len(), 0);
        assert_eq!(scratch.len(), 2);
        assert!(scratch.capacity() >= initial_capacity);

        scratch.drain(..).for_each(drop);
        commands.set_vsync(false);
        drain_window_commands_into_scratch(&mut commands, &mut scratch);

        assert_eq!(commands.queue.len(), 0);
        assert_eq!(scratch.len(), 1);
        assert!(scratch.capacity() >= initial_capacity);
    }

    #[test]
    fn web_canvas_backing_size_tracks_css_rect_and_render_scale() {
        let size = physical_canvas_size(591.0, 754.0, 2.0);
        assert_eq!(size, PhysicalSize::new(1182, 1508));
        assert_ne!(
            size,
            PhysicalSize::new(300, 150),
            "web redraw must not keep the browser canvas default backing size"
        );
    }

    #[test]
    fn web_canvas_scale_factor_tracks_backing_to_css_rect() {
        assert_eq!(
            canvas_scale_factor_from_extents(Some(1280.0), Some(720.0), 2560, 1440),
            Some(2.0)
        );
    }

    #[test]
    fn web_canvas_scale_factor_uses_available_axis() {
        assert_eq!(
            canvas_scale_factor_from_extents(Some(640.0), None, 960, 720),
            Some(1.5)
        );
        assert_eq!(
            canvas_scale_factor_from_extents(None, Some(480.0), 960, 720),
            Some(1.5)
        );
    }

    #[test]
    fn web_render_scale_policy_uses_dpr_fixed_or_cap() {
        assert_eq!(
            web_render_scale_from_values(WebRenderScaleMode::DevicePixelRatio, 1.0, 1.5, 2.0),
            2.0
        );
        assert_eq!(
            web_render_scale_from_values(WebRenderScaleMode::Fixed, 1.25, 3.0, 2.0),
            1.25
        );
        assert_eq!(
            web_render_scale_from_values(WebRenderScaleMode::Capped, 1.0, 1.5, 2.0),
            1.5
        );
    }

    #[test]
    fn native_frame_interval_positive_target_wins() {
        assert_eq!(
            native_frame_interval(120, true, Some(144_000)),
            Some(Duration::from_secs_f64(1.0 / 120.0))
        );
        assert_eq!(
            native_frame_interval(30, false, None),
            Some(Duration::from_secs_f64(1.0 / 30.0))
        );
    }

    #[test]
    fn native_frame_interval_uses_monitor_rate_for_vsync() {
        assert_eq!(
            native_frame_interval(-1, true, Some(144_000)),
            Some(Duration::from_secs_f64(1000.0 / 144_000.0))
        );
        assert_eq!(
            native_frame_interval(0, true, Some(120_000)),
            Some(Duration::from_secs_f64(1000.0 / 120_000.0))
        );
    }

    #[test]
    fn native_frame_interval_uses_vsync_fallback_when_monitor_rate_is_missing() {
        assert_eq!(
            native_frame_interval(-1, true, None),
            Some(Duration::from_secs_f64(1.0 / 60.0))
        );
        assert_eq!(
            native_frame_interval(0, true, None),
            Some(Duration::from_secs_f64(1.0 / 60.0))
        );
    }

    #[test]
    fn native_frame_interval_uncaps_only_when_vsync_is_disabled() {
        assert_eq!(native_frame_interval(-1, false, Some(60_000)), None);
        assert_eq!(native_frame_interval(0, false, None), None);
    }

    #[test]
    fn native_frame_due_allows_first_or_uncapped_frame() {
        let now = Instant::now();
        assert!(native_frame_due(
            None,
            now,
            Some(Duration::from_secs_f64(1.0 / 60.0))
        ));
        assert!(native_frame_due(Some(now), now, None));
    }

    #[test]
    fn native_frame_due_throttles_duplicate_redraws() {
        let start = Instant::now();
        let interval = Some(Duration::from_secs_f64(1.0 / 60.0));
        assert!(!native_frame_due(
            Some(start),
            start + Duration::from_millis(8),
            interval
        ));
        assert!(native_frame_due(
            Some(start),
            start + Duration::from_millis(17),
            interval
        ));
    }

    #[test]
    fn adding_winit_provider_preserves_existing_gamepad_provider() {
        // Regression guard for the runner wiring: `prepare_app` must *add* the
        // winit provider, not replace the registry, or the gamepad provider that
        // `InputPlugin` registered (gilrs) is silently dropped.
        use acacia_input::provider::MockProvider;
        use acacia_input::InputProviderRegistry;

        let mut registry = InputProviderRegistry::new();
        let pad = DeviceInfo {
            id: DeviceId(50),
            device_type: "Gamepad",
            name: "Pad".to_string(),
            controls: vec![],
        };
        registry.add(Box::new(MockProvider::with_devices(vec![pad])));

        let queue = Arc::new(Mutex::new(Vec::new()));
        registry.add(Box::new(WinitInputProvider::new(queue)));

        // `poll` refreshes the aggregated device list across providers.
        let mut events = Vec::new();
        registry.poll(&mut events);
        let types: Vec<&str> = registry.devices().iter().map(|d| d.device_type).collect();
        assert!(types.contains(&"Gamepad"), "gamepad provider was dropped");
        assert!(types.contains(&"Keyboard"));
        assert!(types.contains(&"Mouse"));
    }
}
