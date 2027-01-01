//! Browser motion sensor bridge (`DeviceMotionEvent` and
//! `DeviceOrientationEvent`) with opt-in permission handling and no-sensor
//! detection.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use acacia_input_core::provider::{
    ACCELEROMETER_DEVICE_ID, ATTITUDE_SENSOR_DEVICE_ID, GYROSCOPE_DEVICE_ID, InputDeviceDescription, QueuedInputEvent,
};
use acacia_input_core::types::{InputValue, MotionSensorPermission};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::prelude::wasm_bindgen;
use wasm_bindgen::{JsCast, JsValue};
use winit::event_loop::EventLoopProxy;

use super::super::AcaciaEvent;
use super::super::input::SharedInputQueue;
use super::super::pen_and_sensors::MotionSensorBackend;
use super::super::pen_and_sensors::sensors::{
    accelerometer_device_description, attitude_sensor_device_description, decode_web_accelerometer_sample,
    decode_web_attitude_sample, decode_web_gyroscope_sample, gyroscope_device_description,
};
use super::super::pen_and_sensors::web_state::{WebPromptRetry, WebSensorAction, WebSensorStateMachine};

/// Duration a non-prompt browser has to deliver at least one non-null sensor
/// reading before being treated as having no motion sensors (`Denied`).
const SENSOR_PROBE_TIMEOUT_MS: i32 = 500;

#[wasm_bindgen]
extern "C" {
    type GlobalSensors;

    #[wasm_bindgen(method, getter, js_name = DeviceMotionEvent)]
    fn device_motion_event(this: &GlobalSensors) -> JsValue;

    #[wasm_bindgen(method, getter, js_name = DeviceOrientationEvent)]
    fn device_orientation_event(this: &GlobalSensors) -> JsValue;

    type PermissionConstructor;

    #[wasm_bindgen(method, getter, js_name = requestPermission)]
    fn request_permission_fn(this: &PermissionConstructor) -> JsValue;

    #[wasm_bindgen(method, catch, js_name = requestPermission)]
    fn call_request_permission(this: &PermissionConstructor) -> Result<JsValue, JsValue>;

    type JsPromise;

    #[wasm_bindgen(method, js_name = then)]
    fn then2(this: &JsPromise, on_fulfilled: &JsValue, on_rejected: &JsValue) -> JsValue;
}

/// Shared state bridged between `WinitInputProvider` (`Send`) and the
/// single-threaded DOM listeners on the browser main thread.
pub(in super::super) struct WebSensorBridgeState {
    enabled: bool,
    pending_enabled: Option<bool>,
    permission: MotionSensorPermission,
}

pub(in super::super) struct WebMotionSensorBackend {
    shared: Arc<Mutex<WebSensorBridgeState>>,
    event_proxy: EventLoopProxy<AcaciaEvent>,
}

impl WebMotionSensorBackend {
    pub(in super::super) fn new(event_proxy: EventLoopProxy<AcaciaEvent>) -> (Self, Arc<Mutex<WebSensorBridgeState>>) {
        let shared = Arc::new(Mutex::new(WebSensorBridgeState {
            enabled: false,
            pending_enabled: None,
            permission: MotionSensorPermission::Undetermined,
        }));
        (
            Self {
                shared: shared.clone(),
                event_proxy,
            },
            shared,
        )
    }
}

impl MotionSensorBackend for WebMotionSensorBackend {
    fn set_enabled(&mut self, enabled: bool) {
        if let Ok(mut state) = self.shared.lock() {
            state.enabled = enabled;
            state.pending_enabled = Some(enabled);
            if enabled {
                if state.permission == MotionSensorPermission::Undetermined {
                    state.permission = MotionSensorPermission::Pending;
                }
            } else if state.permission == MotionSensorPermission::Pending {
                state.permission = MotionSensorPermission::Undetermined;
            }
        }
        let _ = self.event_proxy.send_event(AcaciaEvent::WebMotionSensorsChanged);
    }

    fn permission(&self) -> MotionSensorPermission {
        self.shared
            .lock()
            .expect("web motion sensor state lock poisoned")
            .permission
    }

    fn poll(&mut self, _events: &mut Vec<QueuedInputEvent>, _devices: &mut Vec<InputDeviceDescription>) {}
}

struct PendingPromptClosures {
    _on_ok: Closure<dyn FnMut(JsValue)>,
    _on_err: Closure<dyn FnMut(JsValue)>,
}

struct ProbeTimer {
    id: i32,
    closure: Closure<dyn FnMut()>,
}

struct WebMotionInner {
    machine: WebSensorStateMachine,
    input_queue: SharedInputQueue,
    bridge_state: Arc<Mutex<WebSensorBridgeState>>,
    event_proxy: EventLoopProxy<AcaciaEvent>,
    motion_listener: Option<Closure<dyn FnMut(web_sys::Event)>>,
    orientation_listener: Option<Closure<dyn FnMut(web_sys::Event)>>,
    pending_prompt: Option<PendingPromptClosures>,
    probe_timer: Option<ProbeTimer>,
    retired_prompt: Option<PendingPromptClosures>,
    retired_probe: Option<Closure<dyn FnMut()>>,
    retired_motion: Option<Closure<dyn FnMut(web_sys::Event)>>,
    retired_orientation: Option<Closure<dyn FnMut(web_sys::Event)>>,
    unavailable_warned: bool,
}

/// Browser main-thread owner of `devicemotion` and `deviceorientation`
/// listeners. Starts with zero listeners attached until enabled by the game.
#[derive(Clone)]
pub(in super::super) struct WebMotionSensors {
    inner: Rc<RefCell<WebMotionInner>>,
}

impl WebMotionSensors {
    pub(in super::super) fn new(
        input_queue: SharedInputQueue,
        bridge_state: Arc<Mutex<WebSensorBridgeState>>,
        event_proxy: EventLoopProxy<AcaciaEvent>,
        needs_prompt: bool,
    ) -> Self {
        Self {
            inner: Rc::new(RefCell::new(WebMotionInner {
                machine: WebSensorStateMachine::new(needs_prompt),
                input_queue,
                bridge_state,
                event_proxy,
                motion_listener: None,
                orientation_listener: None,
                pending_prompt: None,
                probe_timer: None,
                retired_prompt: None,
                retired_probe: None,
                retired_motion: None,
                retired_orientation: None,
                unavailable_warned: false,
            })),
        }
    }

    pub(in super::super) fn sync_pending_enabled(&self) {
        let pending = {
            let inner = self.inner.borrow();
            inner
                .bridge_state
                .lock()
                .expect("web motion sensor state lock poisoned")
                .pending_enabled
                .take()
        };
        if let Some(enabled) = pending {
            self.set_enabled(enabled);
        }
    }

    pub(in super::super) fn set_enabled(&self, enabled: bool) {
        let action = {
            let mut inner = self.inner.borrow_mut();
            let action = if enabled {
                inner.machine.request_enable()
            } else {
                inner.machine.request_disable()
            };
            sync_permission(&inner);
            action
        };
        self.apply_action(action);
    }

    /// Called inside a browser user-gesture handler (`pointerdown`,
    /// `pointerup`, or `keydown`) so an iOS Safari prompt deferred outside a
    /// gesture runs cleanly.
    pub(in super::super) fn on_user_gesture(&self) {
        let action = {
            let mut inner = self.inner.borrow_mut();
            let action = inner.machine.on_user_gesture();
            sync_permission(&inner);
            action
        };
        self.apply_action(action);
    }

    /// Drops retired JS closures after the callbacks that queued them have
    /// returned to the event loop.
    pub(in super::super) fn clear_retired_closures(&self) {
        let mut inner = self.inner.borrow_mut();
        inner.retired_prompt = None;
        inner.retired_probe = None;
        inner.retired_motion = None;
        inner.retired_orientation = None;
    }

    pub(in super::super) fn detach_all(&self) {
        let mut inner = self.inner.borrow_mut();
        let _ = inner.machine.request_disable();
        clear_probe_timer(&mut inner);
        detach_listeners(&mut inner, false);
        inner.pending_prompt = None;
        inner.retired_prompt = None;
        inner.retired_probe = None;
        inner.retired_motion = None;
        inner.retired_orientation = None;
        sync_permission(&inner);
    }

    fn apply_action(&self, action: WebSensorAction) {
        match action {
            WebSensorAction::None => {}
            WebSensorAction::AttachListeners => {
                self.attach_listeners();
            }
            WebSensorAction::DetachListeners => {
                let mut inner = self.inner.borrow_mut();
                clear_probe_timer(&mut inner);
                detach_listeners(&mut inner, false);
                sync_permission(&inner);
            }
            WebSensorAction::PromptPermission => self.start_permission_prompt(),
        }
    }

    fn start_permission_prompt(&self) {
        let Some(window) = web_sys::window() else {
            return;
        };
        let globals: &GlobalSensors = window.unchecked_ref();
        let target = permission_ctor(globals.device_motion_event())
            .or_else(|| permission_ctor(globals.device_orientation_event()));
        let Some(ctor) = target else {
            let action = {
                let mut inner = self.inner.borrow_mut();
                let action = inner.machine.on_prompt_result(true);
                sync_permission(&inner);
                action
            };
            self.apply_action(action);
            return;
        };
        let promise = match ctor.unchecked_ref::<PermissionConstructor>().call_request_permission() {
            Ok(value) => value,
            Err(_) => {
                let mut inner = self.inner.borrow_mut();
                if inner.machine.on_prompt_requires_gesture() == WebPromptRetry::ExhaustedDenied {
                    warn_unavailable_once(&mut inner);
                }
                sync_permission(&inner);
                return;
            }
        };

        let weak_ok = Rc::downgrade(&self.inner);
        let on_ok = Closure::<dyn FnMut(JsValue)>::new(move |value: JsValue| {
            let Some(inner_rc) = weak_ok.upgrade() else {
                return;
            };
            let sensors = WebMotionSensors { inner: inner_rc };
            let granted = value.as_string().is_some_and(|state| state == "granted");
            let action = {
                let mut inner = sensors.inner.borrow_mut();
                retire_pending_prompt(&mut inner);
                let action = inner.machine.on_prompt_result(granted);
                sync_permission(&inner);
                action
            };
            sensors.apply_action(action);
        });
        let weak_err = Rc::downgrade(&self.inner);
        let on_err = Closure::<dyn FnMut(JsValue)>::new(move |_error: JsValue| {
            let Some(inner_rc) = weak_err.upgrade() else {
                return;
            };
            let mut inner = inner_rc.borrow_mut();
            retire_pending_prompt(&mut inner);
            if inner.machine.on_prompt_requires_gesture() == WebPromptRetry::ExhaustedDenied {
                warn_unavailable_once(&mut inner);
            }
            sync_permission(&inner);
        });

        let js_promise: &JsPromise = promise.unchecked_ref();
        let _ = js_promise.then2(on_ok.as_ref().unchecked_ref(), on_err.as_ref().unchecked_ref());
        let mut inner = self.inner.borrow_mut();
        inner.pending_prompt = Some(PendingPromptClosures {
            _on_ok: on_ok,
            _on_err: on_err,
        });
    }

    fn attach_listeners(&self) {
        let Some(window) = web_sys::window() else {
            return;
        };
        let mut inner = self.inner.borrow_mut();
        if inner.motion_listener.is_none() {
            let queue = inner.input_queue.clone();
            let bridge_state = inner.bridge_state.clone();
            let weak = Rc::downgrade(&self.inner);
            let listener = Closure::<dyn FnMut(web_sys::Event)>::new(move |event: web_sys::Event| {
                if !bridge_state.lock().is_ok_and(|state| state.enabled) {
                    return;
                }
                let Some(motion) = event.dyn_ref::<web_sys::DeviceMotionEvent>() else {
                    return;
                };
                let gyro = motion
                    .rotation_rate()
                    .and_then(|rate| decode_web_gyroscope_sample(rate.alpha(), rate.beta(), rate.gamma()));
                let accel = motion
                    .acceleration_including_gravity()
                    .and_then(|acc| decode_web_accelerometer_sample(acc.x(), acc.y(), acc.z()));
                if gyro.is_some() || accel.is_some() {
                    if let Ok(mut q) = queue.lock() {
                        if let Some(gyro) = gyro {
                            q.ensure_device(GYROSCOPE_DEVICE_ID, gyroscope_device_description);
                            q.push_control(QueuedInputEvent {
                                device_id: GYROSCOPE_DEVICE_ID,
                                control_path: "Gyroscope/AngularVelocity".into(),
                                value: InputValue::Vector3(gyro.into()),
                            });
                        }
                        if let Some(accel) = accel {
                            q.ensure_device(ACCELEROMETER_DEVICE_ID, accelerometer_device_description);
                            q.push_control(QueuedInputEvent {
                                device_id: ACCELEROMETER_DEVICE_ID,
                                control_path: "Accelerometer/Acceleration".into(),
                                value: InputValue::Vector3(accel.into()),
                            });
                        }
                    }
                    if let Some(inner_rc) = weak.upgrade() {
                        let mut inner = inner_rc.borrow_mut();
                        inner.machine.on_sensor_reading();
                        clear_probe_timer(&mut inner);
                        sync_permission(&inner);
                    }
                } else if let Some(inner_rc) = weak.upgrade() {
                    let mut inner = inner_rc.borrow_mut();
                    if inner.machine.on_null_motion_event() == WebSensorAction::DetachListeners {
                        clear_probe_timer(&mut inner);
                        detach_listeners(&mut inner, true);
                        warn_unavailable_once(&mut inner);
                    }
                    sync_permission(&inner);
                }
            });
            if window
                .add_event_listener_with_callback("devicemotion", listener.as_ref().unchecked_ref())
                .is_ok()
            {
                inner.motion_listener = Some(listener);
            }
        }
        if inner.orientation_listener.is_none() {
            let queue = inner.input_queue.clone();
            let bridge_state = inner.bridge_state.clone();
            let weak = Rc::downgrade(&self.inner);
            let listener = Closure::<dyn FnMut(web_sys::Event)>::new(move |event: web_sys::Event| {
                if !bridge_state.lock().is_ok_and(|state| state.enabled) {
                    return;
                }
                let Some(orientation) = event.dyn_ref::<web_sys::DeviceOrientationEvent>() else {
                    return;
                };
                if let Some(attitude) =
                    decode_web_attitude_sample(orientation.alpha(), orientation.beta(), orientation.gamma())
                {
                    if let Ok(mut q) = queue.lock() {
                        q.ensure_device(ATTITUDE_SENSOR_DEVICE_ID, attitude_sensor_device_description);
                        q.push_control(QueuedInputEvent {
                            device_id: ATTITUDE_SENSOR_DEVICE_ID,
                            control_path: "AttitudeSensor/Attitude".into(),
                            value: InputValue::Quaternion(attitude.into()),
                        });
                    }
                    if let Some(inner_rc) = weak.upgrade() {
                        let mut inner = inner_rc.borrow_mut();
                        inner.machine.on_sensor_reading();
                        clear_probe_timer(&mut inner);
                        sync_permission(&inner);
                    }
                } else if let Some(inner_rc) = weak.upgrade() {
                    let mut inner = inner_rc.borrow_mut();
                    if inner.machine.on_null_orientation_event() == WebSensorAction::DetachListeners {
                        clear_probe_timer(&mut inner);
                        detach_listeners(&mut inner, true);
                        warn_unavailable_once(&mut inner);
                    }
                    sync_permission(&inner);
                }
            });
            if window
                .add_event_listener_with_callback("deviceorientation", listener.as_ref().unchecked_ref())
                .is_ok()
            {
                inner.orientation_listener = Some(listener);
            }
        }
        if inner.machine.is_probing_sensors() && inner.probe_timer.is_none() {
            let weak = Rc::downgrade(&self.inner);
            let closure = Closure::<dyn FnMut()>::new(move || {
                let Some(inner_rc) = weak.upgrade() else {
                    return;
                };
                let mut inner = inner_rc.borrow_mut();
                if let Some(timer) = inner.probe_timer.take() {
                    inner.retired_probe = Some(timer.closure);
                    let _ = inner.event_proxy.send_event(AcaciaEvent::WebMotionCleanup);
                }
                if inner.machine.on_no_sensors_detected() == WebSensorAction::DetachListeners {
                    detach_listeners(&mut inner, false);
                    warn_unavailable_once(&mut inner);
                }
                sync_permission(&inner);
            });
            if let Ok(id) = window.set_timeout_with_callback_and_timeout_and_arguments_0(
                closure.as_ref().unchecked_ref(),
                SENSOR_PROBE_TIMEOUT_MS,
            ) {
                inner.probe_timer = Some(ProbeTimer { id, closure });
            }
        }
        sync_permission(&inner);
    }
}

pub(in super::super) fn browser_has_motion_sensors() -> bool {
    let Some(window) = web_sys::window() else {
        return false;
    };
    let globals: &GlobalSensors = window.unchecked_ref();
    let has_motion = !globals.device_motion_event().is_undefined() && !globals.device_motion_event().is_null();
    let has_orientation =
        !globals.device_orientation_event().is_undefined() && !globals.device_orientation_event().is_null();
    has_motion || has_orientation
}

pub(in super::super) fn browser_needs_permission_prompt() -> bool {
    let Some(window) = web_sys::window() else {
        return false;
    };
    let globals: &GlobalSensors = window.unchecked_ref();
    permission_ctor(globals.device_motion_event()).is_some()
        || permission_ctor(globals.device_orientation_event()).is_some()
}

fn permission_ctor(ctor: JsValue) -> Option<JsValue> {
    if ctor.is_undefined() || ctor.is_null() {
        return None;
    }
    let func = ctor.unchecked_ref::<PermissionConstructor>().request_permission_fn();
    func.is_function().then_some(ctor)
}

fn sync_permission(inner: &WebMotionInner) {
    inner
        .bridge_state
        .lock()
        .expect("web motion sensor state lock poisoned")
        .permission = inner.machine.permission();
}

fn warn_unavailable_once(inner: &mut WebMotionInner) {
    if !inner.unavailable_warned {
        inner.unavailable_warned = true;
        tracing::warn!("Motion sensors are unavailable on this browser");
    }
}

fn retire_pending_prompt(inner: &mut WebMotionInner) {
    if let Some(prompt) = inner.pending_prompt.take() {
        inner.retired_prompt = Some(prompt);
        let _ = inner.event_proxy.send_event(AcaciaEvent::WebMotionCleanup);
    }
}

fn clear_probe_timer(inner: &mut WebMotionInner) {
    if let Some(timer) = inner.probe_timer.take()
        && let Some(window) = web_sys::window()
    {
        window.clear_timeout_with_handle(timer.id);
    }
}

fn detach_listeners(inner: &mut WebMotionInner, defer_closure_drop: bool) {
    let window = web_sys::window();
    if let Some(listener) = inner.motion_listener.take() {
        if let Some(window) = &window {
            let _ = window.remove_event_listener_with_callback("devicemotion", listener.as_ref().unchecked_ref());
        }
        if defer_closure_drop {
            inner.retired_motion = Some(listener);
            let _ = inner.event_proxy.send_event(AcaciaEvent::WebMotionCleanup);
        }
    }
    if let Some(listener) = inner.orientation_listener.take() {
        if let Some(window) = &window {
            let _ = window.remove_event_listener_with_callback("deviceorientation", listener.as_ref().unchecked_ref());
        }
        if defer_closure_drop {
            inner.retired_orientation = Some(listener);
            let _ = inner.event_proxy.send_event(AcaciaEvent::WebMotionCleanup);
        }
    }
    if let Ok(mut q) = inner.input_queue.lock() {
        q.drop_motion_sensor_devices_and_events();
    }
}
