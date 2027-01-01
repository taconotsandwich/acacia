use std::{
    cell::{Cell, RefCell},
    collections::BTreeSet,
    rc::Rc,
    sync::Arc,
};

use acacia_app::{PlayerSettings, WebCanvasResizePolicy};
use acacia_input_core::provider::PEN_DEVICE_ID;
use acacia_input_core::raw::touch::MAX_FINGERS;
use acacia_input_core::types::InputValue;
use wasm_bindgen::{JsCast, closure::Closure};
use winit::dpi::PhysicalSize;
use winit::event_loop::EventLoopProxy;
use winit::window::Window;

use super::AcaciaEvent;
use super::frame_timing::{canvas_scale_factor_from_extents, physical_canvas_size, positive_f64, web_render_scale};
use super::input::{
    SharedInputQueue, TouchKind, allocate_touch_slot, dom_key_code_to_control_name, emit_touch_control_events,
    pointer_button_name, queue_input, touch_window_events, web_window_pointer_events, web_window_pointer_position,
};
use super::pen_and_sensors::pen::{PenSample, WebPenPhase, pen_device_description, pen_sample_from_web_pointer};
use super::platform_devices::web_sensors::WebMotionSensors;

/// The animation-frame closure, shared with itself so each frame can request
/// the next one.
#[cfg(target_arch = "wasm32")]
type FrameCallback = Rc<RefCell<Option<Closure<dyn FnMut(f64)>>>>;

#[cfg(target_arch = "wasm32")]
pub(super) struct WebFramePump {
    _callback: FrameCallback,
}

#[cfg(target_arch = "wasm32")]
impl WebFramePump {
    pub(super) fn start(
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

        Self { _callback: callback }
    }
}

#[cfg(target_arch = "wasm32")]
fn request_animation_frame(callback: &FrameCallback) {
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
pub(super) fn set_web_runtime_error(text: String) {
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

#[cfg(target_arch = "wasm32")]
pub(super) struct WebInputBridge {
    _listeners: Vec<Closure<dyn FnMut(web_sys::Event)>>,
    motion_sensors: Option<WebMotionSensors>,
}

#[cfg(target_arch = "wasm32")]
impl Drop for WebInputBridge {
    fn drop(&mut self) {
        if let Some(sensors) = &self.motion_sensors {
            sensors.detach_all();
        }
    }
}

#[cfg(target_arch = "wasm32")]
#[derive(Clone, Copy)]
pub(super) struct WebCanvasMetrics {
    pub(super) size: PhysicalSize<u32>,
    pub(super) scale_factor: f64,
}

/// The contact holding each finger slot: its pointer id, and whether it is
/// a finger, which the window also follows as a touch pointer. A pen holds a
/// slot for gameplay only, as winit reports it to the window as the mouse.
#[cfg(target_arch = "wasm32")]
type TouchSlots = Rc<RefCell<[Option<(i32, bool)>; MAX_FINGERS]>>;

#[cfg(target_arch = "wasm32")]
type TouchPositions = Rc<RefCell<[[f32; 2]; MAX_FINGERS]>>;

#[cfg(target_arch = "wasm32")]
type HeldControls = Rc<RefCell<BTreeSet<&'static str>>>;

/// What the four pointer listeners and the blur listener share: a touch
/// contact keeps the same finger slot from `pointerdown` through
/// `pointerup`, and a cancel or a blur releases the buttons an earlier press
/// held and ends the window's press.
#[cfg(target_arch = "wasm32")]
#[derive(Clone)]
struct PointerShared {
    input_queue: SharedInputQueue,
    window: Arc<Window>,
    event_proxy: EventLoopProxy<AcaciaEvent>,
    touch_slots: TouchSlots,
    touch_positions: TouchPositions,
    pressed_buttons: HeldControls,
    pen_active: Rc<Cell<Option<[f32; 2]>>>,
    motion_sensors: Option<WebMotionSensors>,
}

#[cfg(target_arch = "wasm32")]
impl WebInputBridge {
    pub(super) fn install(
        canvas: &web_sys::HtmlCanvasElement,
        input_queue: SharedInputQueue,
        window: Arc<Window>,
        event_proxy: EventLoopProxy<AcaciaEvent>,
        motion_sensors: Option<WebMotionSensors>,
    ) -> Self {
        let mut listeners = Vec::new();
        // Slot table shared across the four pointer listeners so a touch contact
        // keeps the same finger index from `pointerdown` through `pointerup`.
        // The listeners run on the single-threaded JS event loop, so `RefCell`
        // is sufficient — no contention is possible.
        let touch_slots = Rc::new(RefCell::new([None; MAX_FINGERS]));
        let touch_positions = Rc::new(RefCell::new([[0.0; 2]; MAX_FINGERS]));
        let pressed_buttons = Rc::new(RefCell::new(BTreeSet::new()));
        let pressed_keys = Rc::new(RefCell::new(BTreeSet::new()));
        let pen_active = Rc::new(Cell::new(None));
        let pointer = PointerShared {
            input_queue: input_queue.clone(),
            window: window.clone(),
            event_proxy,
            touch_slots: touch_slots.clone(),
            touch_positions: touch_positions.clone(),
            pressed_buttons: pressed_buttons.clone(),
            pen_active,
            motion_sensors: motion_sensors.clone(),
        };
        install_pointer_listener(
            canvas,
            "pointermove",
            PointerDispatch::Position,
            pointer.clone(),
            &mut listeners,
        );
        install_pointer_listener(
            canvas,
            "pointerdown",
            PointerDispatch::Press,
            pointer.clone(),
            &mut listeners,
        );
        install_pointer_listener(
            canvas,
            "pointerup",
            PointerDispatch::Release,
            pointer.clone(),
            &mut listeners,
        );
        install_pointer_listener(
            canvas,
            "pointercancel",
            PointerDispatch::Cancel,
            pointer.clone(),
            &mut listeners,
        );
        install_pointer_listener(
            canvas,
            "pointerleave",
            PointerDispatch::Leave,
            pointer.clone(),
            &mut listeners,
        );
        install_keyboard_listener(
            canvas,
            "keydown",
            true,
            input_queue.clone(),
            window.clone(),
            pressed_keys.clone(),
            motion_sensors.clone(),
            &mut listeners,
        );
        install_keyboard_listener(
            canvas,
            "keyup",
            false,
            input_queue.clone(),
            window.clone(),
            pressed_keys.clone(),
            None,
            &mut listeners,
        );
        install_prevent_default_listener(canvas, "contextmenu", &mut listeners);
        install_blur_listener(canvas, pointer, pressed_keys, &mut listeners);

        Self {
            _listeners: listeners,
            motion_sensors,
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
    Leave,
}

#[cfg(target_arch = "wasm32")]
#[derive(Clone, Copy)]
enum ActivePointerDispatch {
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
    shared: PointerShared,
    listeners: &mut Vec<Closure<dyn FnMut(web_sys::Event)>>,
) {
    let PointerShared {
        input_queue,
        window,
        event_proxy,
        touch_slots,
        touch_positions,
        pressed_buttons,
        pen_active,
        motion_sensors,
    } = shared;
    let canvas_for_event = canvas.clone();
    let listener = Closure::<dyn FnMut(web_sys::Event)>::new(move |event: web_sys::Event| {
        let Some(pointer) = event.dyn_ref::<web_sys::PointerEvent>() else {
            return;
        };

        if matches!(dispatch, PointerDispatch::Press | PointerDispatch::Release)
            && let Some(sensors) = &motion_sensors
        {
            sensors.on_user_gesture();
        }
        let position = canvas_pointer_position(&canvas_for_event, pointer);
        let pointer_type = pointer.pointer_type();
        if pointer_type == "pen" {
            let phase = match dispatch {
                PointerDispatch::Position => WebPenPhase::Move,
                PointerDispatch::Press => WebPenPhase::Down,
                PointerDispatch::Release => WebPenPhase::Up,
                PointerDispatch::Cancel => WebPenPhase::Cancel,
                PointerDispatch::Leave => WebPenPhase::Leave,
            };
            let sample = pen_sample_from_web_pointer(
                position,
                pointer.pressure(),
                pointer.tilt_x(),
                pointer.tilt_y(),
                pointer.twist(),
                pointer.button(),
                pointer.buttons(),
                phase,
            );
            pen_active.set(if matches!(phase, WebPenPhase::Cancel | WebPenPhase::Leave) {
                None
            } else {
                Some(sample.position)
            });
            let mut queue = input_queue.lock().expect("input queue lock poisoned");
            queue.ensure_device(PEN_DEVICE_ID, pen_device_description);
            queue.push_pen_sample(sample);
            drop(queue);
            if matches!(dispatch, PointerDispatch::Leave) {
                window.request_redraw();
                return;
            }
        }
        let dispatch = match dispatch {
            PointerDispatch::Position => ActivePointerDispatch::Position,
            PointerDispatch::Press => ActivePointerDispatch::Press,
            PointerDispatch::Release => ActivePointerDispatch::Release,
            PointerDispatch::Cancel => ActivePointerDispatch::Cancel,
            PointerDispatch::Leave => return,
        };

        event.prevent_default();
        if matches!(dispatch, ActivePointerDispatch::Press) {
            let _ = canvas_for_event.focus();
            let _ = canvas_for_event.set_pointer_capture(pointer.pointer_id());
        }
        let is_touch = matches!(pointer_type.as_str(), "touch" | "pen");
        let kind = match dispatch {
            ActivePointerDispatch::Press => TouchKind::Began,
            ActivePointerDispatch::Position => TouchKind::Moved,
            ActivePointerDispatch::Release => TouchKind::Ended,
            ActivePointerDispatch::Cancel => TouchKind::Canceled,
        };

        // The primary pointer (of any kind) drives the mouse cursor, mirroring
        // the browser's own mouse-event synthesis so that mouse-only content
        // keeps responding to a single touch.
        if pointer.is_primary() {
            queue_input(&input_queue, "Mouse/Position", InputValue::Vector2(position.into()));
            match dispatch {
                ActivePointerDispatch::Position => {}
                ActivePointerDispatch::Press => {
                    if let Some(button) = pointer_button_name(pointer.button()) {
                        pressed_buttons.borrow_mut().insert(button);
                        queue_input(&input_queue, format!("Mouse/{button}"), InputValue::Button(true));
                    }
                }
                ActivePointerDispatch::Release => {
                    if let Some(button) = pointer_button_name(pointer.button()) {
                        pressed_buttons.borrow_mut().remove(button);
                        queue_input(&input_queue, format!("Mouse/{button}"), InputValue::Button(false));
                    }
                }
                ActivePointerDispatch::Cancel => {
                    let buttons = std::mem::take(&mut *pressed_buttons.borrow_mut());
                    for button in buttons {
                        queue_input(&input_queue, format!("Mouse/{button}"), InputValue::Button(false));
                    }
                }
            }
        }

        // Every touch/pen contact — primary or not — additionally drives its own
        // finger slot, so multi-touch gestures (pinch, two-finger pan) reach the
        // input system instead of being collapsed onto the single mouse cursor.
        let slot = if is_touch {
            let mut slots = touch_slots.borrow_mut();
            let contact = (pointer.pointer_id(), pointer_type == "touch");
            let slot = allocate_touch_slot(&mut slots[..], contact, kind == TouchKind::Began);
            if let Some(slot) = slot {
                let pressure = Some(pointer.pressure());
                let previous_position = touch_positions.borrow()[slot];
                touch_positions.borrow_mut()[slot] = position;
                emit_touch_control_events(
                    slot,
                    kind,
                    position,
                    previous_position,
                    pressure,
                    |control_path, value| {
                        queue_input(&input_queue, control_path, value);
                    },
                );
                if kind.is_terminal() {
                    slots[slot] = None;
                }
            }
            slot
        } else {
            None
        };

        // winit reports no finger and no mouse's or pen's cancel: without
        // these a finger would press nothing in the UI, and a cancelled
        // mouse or pen press would wait for a release that never comes.
        let window_position = window_pointer_position(pointer);
        for event in web_window_pointer_events(&pointer_type, kind, slot, window_position, Some(pointer.pressure())) {
            let _ = event_proxy.send_event(AcaciaEvent::WebPointer(event));
        }

        if matches!(dispatch, ActivePointerDispatch::Release | ActivePointerDispatch::Cancel) {
            let _ = canvas_for_event.release_pointer_capture(pointer.pointer_id());
        }

        window.request_redraw();
    });

    if let Err(err) = canvas.add_event_listener_with_callback(event_name, listener.as_ref().unchecked_ref()) {
        eprintln!("failed to install web pointer input listener for {event_name}: {err:?}");
        return;
    }
    listeners.push(listener);
}

#[cfg(target_arch = "wasm32")]
#[allow(clippy::too_many_arguments)]
fn install_keyboard_listener(
    canvas: &web_sys::HtmlCanvasElement,
    event_name: &'static str,
    pressed: bool,
    input_queue: SharedInputQueue,
    window: Arc<Window>,
    pressed_keys: HeldControls,
    motion_sensors: Option<WebMotionSensors>,
    listeners: &mut Vec<Closure<dyn FnMut(web_sys::Event)>>,
) {
    let listener = Closure::<dyn FnMut(web_sys::Event)>::new(move |event: web_sys::Event| {
        if pressed && let Some(sensors) = &motion_sensors {
            sensors.on_user_gesture();
        }
        let Some(keyboard) = event.dyn_ref::<web_sys::KeyboardEvent>() else {
            return;
        };
        let Some(name) = dom_key_code_to_control_name(&keyboard.code()) else {
            return;
        };

        event.prevent_default();
        if pressed {
            pressed_keys.borrow_mut().insert(name);
        } else {
            pressed_keys.borrow_mut().remove(name);
        }
        queue_input(&input_queue, format!("Keyboard/{name}"), InputValue::Button(pressed));
        window.request_redraw();
    });

    if let Err(err) = canvas.add_event_listener_with_callback(event_name, listener.as_ref().unchecked_ref()) {
        eprintln!("failed to install web keyboard input listener for {event_name}: {err:?}");
        return;
    }
    listeners.push(listener);
}

#[cfg(target_arch = "wasm32")]
fn install_prevent_default_listener(
    canvas: &web_sys::HtmlCanvasElement,
    event_name: &'static str,
    listeners: &mut Vec<Closure<dyn FnMut(web_sys::Event)>>,
) {
    let listener = Closure::<dyn FnMut(web_sys::Event)>::new(|event: web_sys::Event| {
        event.prevent_default();
    });
    if let Err(err) = canvas.add_event_listener_with_callback(event_name, listener.as_ref().unchecked_ref()) {
        eprintln!("failed to install web {event_name} listener: {err:?}");
        return;
    }
    listeners.push(listener);
}

#[cfg(target_arch = "wasm32")]
fn install_blur_listener(
    canvas: &web_sys::HtmlCanvasElement,
    shared: PointerShared,
    pressed_keys: HeldControls,
    listeners: &mut Vec<Closure<dyn FnMut(web_sys::Event)>>,
) {
    let PointerShared {
        input_queue,
        window: render_window,
        event_proxy,
        touch_slots,
        touch_positions,
        pressed_buttons,
        pen_active,
        motion_sensors: _,
    } = shared;
    let listener = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
        if let Some(position) = pen_active.replace(None) {
            let mut queue = input_queue.lock().expect("input queue lock poisoned");
            queue.push_pen_sample(PenSample::released(position));
        }
        for key in std::mem::take(&mut *pressed_keys.borrow_mut()) {
            queue_input(&input_queue, format!("Keyboard/{key}"), InputValue::Button(false));
        }
        for button in std::mem::take(&mut *pressed_buttons.borrow_mut()) {
            queue_input(&input_queue, format!("Mouse/{button}"), InputValue::Button(false));
        }

        let active_touches = {
            let slots = touch_slots.borrow();
            let positions = touch_positions.borrow();
            slots
                .iter()
                .enumerate()
                .filter_map(|(slot, contact)| contact.map(|(_, finger)| (slot, finger, positions[slot])))
                .collect::<Vec<_>>()
        };
        *touch_slots.borrow_mut() = [None; MAX_FINGERS];
        for (slot, finger, position) in active_touches {
            emit_touch_control_events(
                slot,
                TouchKind::Canceled,
                position,
                position,
                Some(0.0),
                |control_path, value| {
                    queue_input(&input_queue, control_path, value);
                },
            );
            // The contact's later release finds no slot, so the window's
            // touch pointer ends here as well.
            if finger {
                for event in touch_window_events(slot, TouchKind::Canceled, position, Some(0.0)) {
                    let _ = event_proxy.send_event(AcaciaEvent::WebPointer(event));
                }
            }
        }
        render_window.request_redraw();
    });

    let mut installed = false;
    match canvas.add_event_listener_with_callback("blur", listener.as_ref().unchecked_ref()) {
        Ok(()) => installed = true,
        Err(err) => eprintln!("failed to install web canvas blur listener: {err:?}"),
    }

    match web_sys::window() {
        Some(browser_window) => {
            match browser_window.add_event_listener_with_callback("blur", listener.as_ref().unchecked_ref()) {
                Ok(()) => installed = true,
                Err(err) => eprintln!("failed to install web window blur listener: {err:?}"),
            }
        }
        None => eprintln!("failed to install web window blur listener: browser window not found"),
    }

    if installed {
        listeners.push(listener);
    }
}

/// Where `event` lands in the window, as winit places the mouse: its CSS
/// offset in the canvas, read as the fraction winit reads, times
/// `devicePixelRatio`.
#[cfg(target_arch = "wasm32")]
fn window_pointer_position(event: &web_sys::PointerEvent) -> [f32; 2] {
    use wasm_bindgen::prelude::wasm_bindgen;

    #[wasm_bindgen]
    extern "C" {
        /// A mouse event's fractional `offsetX` and `offsetY`, which
        /// `web_sys` reads as whole pixels.
        type PointerOffset;

        #[wasm_bindgen(method, getter, js_name = offsetX)]
        fn offset_x(this: &PointerOffset) -> f64;

        #[wasm_bindgen(method, getter, js_name = offsetY)]
        fn offset_y(this: &PointerOffset) -> f64;
    }

    let offset: &PointerOffset = event.unchecked_ref();
    let device_pixel_ratio = web_sys::window().map_or(1.0, |window| window.device_pixel_ratio());
    web_window_pointer_position([offset.offset_x(), offset.offset_y()], device_pixel_ratio)
}

#[cfg(target_arch = "wasm32")]
fn canvas_pointer_position(canvas: &web_sys::HtmlCanvasElement, event: &web_sys::PointerEvent) -> [f32; 2] {
    let rect = canvas.get_bounding_client_rect();
    let css_width = rect.width().max(1.0);
    let css_height = rect.height().max(1.0);
    let backing_width = f64::from(canvas.width().max(1));
    let backing_height = f64::from(canvas.height().max(1));
    let x = ((f64::from(event.client_x()) - rect.left()) * backing_width / css_width).clamp(0.0, backing_width);
    let y = ((f64::from(event.client_y()) - rect.top()) * backing_height / css_height).clamp(0.0, backing_height);
    [x as f32, y as f32]
}

#[cfg(target_arch = "wasm32")]
pub(super) fn sync_canvas_backing_metrics(
    canvas: &web_sys::HtmlCanvasElement,
    config: &PlayerSettings,
) -> WebCanvasMetrics {
    let fallback_width = canvas.width().max(1);
    let fallback_height = canvas.height().max(1);
    let fallback_size = PhysicalSize::new(fallback_width, fallback_height);
    let rect = canvas.get_bounding_client_rect();
    let rect_css_width = positive_f64(rect.width());
    let rect_css_height = positive_f64(rect.height());

    if matches!(config.web_canvas_resize_policy, WebCanvasResizePolicy::Manual) {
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
        scale_factor: canvas_scale_factor_from_extents(Some(css_width), Some(css_height), width, height)
            .unwrap_or(scale),
    }
}
