//! Browser motion sensor bridge (`DeviceMotionEvent` and
//! `DeviceOrientationEvent`) with opt-in permission handling.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use acacia_input_core::provider::{InputDeviceDescription, QueuedInputEvent};
use acacia_input_core::types::{InputValue, MotionSensorPermission};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::prelude::wasm_bindgen;
use wasm_bindgen::{JsCast, JsValue};
use winit::event_loop::EventLoopProxy;

use super::super::AcaciaEvent;
use super::super::input::SharedInputQueue;
use super::super::pen_and_sensors::{
    ACCELEROMETER_DEVICE_ID, ATTITUDE_SENSOR_DEVICE_ID, GYROSCOPE_DEVICE_ID, MotionSensorBackend, WebSensorAction,
    WebSensorStateMachine, accelerometer_device_description, attitude_sensor_device_description,
    gyroscope_device_description, sanitize_vec3, web_attitude_quaternion, web_gyroscope_rad_per_sec,
};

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
    permission: MotionSensorPermission,
    needs_prompt: bool,
}

pub(in super::super) struct WebMotionSensorBackend {
    shared: Arc<Mutex<WebSensorBridgeState>>,
    event_proxy: EventLoopProxy<AcaciaEvent>,
}

impl WebMotionSensorBackend {
    pub(in super::super) fn new(
        event_proxy: EventLoopProxy<AcaciaEvent>,
        needs_prompt: bool,
    ) -> (Self, Arc<Mutex<WebSensorBridgeState>>) {
        let shared = Arc::new(Mutex::new(WebSensorBridgeState {
            enabled: false,
            permission: MotionSensorPermission::Undetermined,
            needs_prompt,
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
            if enabled {
                if state.permission == MotionSensorPermission::Undetermined {
                    state.permission = if state.needs_prompt {
                        MotionSensorPermission::Pending
                    } else {
                        MotionSensorPermission::Granted
                    };
                }
            } else if state.permission == MotionSensorPermission::Pending {
                state.permission = MotionSensorPermission::Undetermined;
            }
        }
        let _ = self
            .event_proxy
            .send_event(AcaciaEvent::WebMotionSensorsEnabled(enabled));
    }

    fn permission(&self) -> MotionSensorPermission {
        self.shared
            .lock()
            .expect("web motion sensor state lock poisoned")
            .permission
    }

    fn poll(&mut self, _events: &mut Vec<QueuedInputEvent>, _devices: &mut Vec<InputDeviceDescription>) {}
}

struct WebMotionInner {
    machine: WebSensorStateMachine,
    input_queue: SharedInputQueue,
    bridge_state: Arc<Mutex<WebSensorBridgeState>>,
    motion_listener: Option<Closure<dyn FnMut(web_sys::Event)>>,
    orientation_listener: Option<Closure<dyn FnMut(web_sys::Event)>>,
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
        needs_prompt: bool,
    ) -> Self {
        Self {
            inner: Rc::new(RefCell::new(WebMotionInner {
                machine: WebSensorStateMachine::new(needs_prompt),
                input_queue,
                bridge_state,
                motion_listener: None,
                orientation_listener: None,
            })),
        }
    }

    pub(in super::super) fn set_enabled(&self, enabled: bool) {
        let action = {
            let mut inner = self.inner.borrow_mut();
            let action = if enabled {
                inner.machine.request_enable(false)
            } else {
                inner.machine.request_disable()
            };
            sync_permission(&inner);
            action
        };
        self.apply_action(action);
    }

    /// Called inside a browser user-gesture handler (`pointerdown`/`keydown`)
    /// so an iOS Safari prompt deferred outside a gesture runs cleanly.
    pub(in super::super) fn on_user_gesture(&self) {
        let action = {
            let mut inner = self.inner.borrow_mut();
            let action = inner.machine.on_user_gesture();
            sync_permission(&inner);
            action
        };
        self.apply_action(action);
    }

    pub(in super::super) fn detach_all(&self) {
        let mut inner = self.inner.borrow_mut();
        let _ = inner.machine.request_disable();
        detach_listeners(&mut inner);
        sync_permission(&inner);
    }

    fn apply_action(&self, action: WebSensorAction) {
        match action {
            WebSensorAction::None => {}
            WebSensorAction::AttachListeners => {
                let mut inner = self.inner.borrow_mut();
                attach_listeners(&mut inner);
                sync_permission(&inner);
            }
            WebSensorAction::DetachListeners => {
                let mut inner = self.inner.borrow_mut();
                detach_listeners(&mut inner);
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
                inner.machine.on_prompt_requires_gesture();
                sync_permission(&inner);
                return;
            }
        };
        let weak_ok = Rc::downgrade(&self.inner);
        let on_ok = Closure::once_into_js(move |value: JsValue| {
            let Some(inner_rc) = weak_ok.upgrade() else {
                return;
            };
            let sensors = WebMotionSensors { inner: inner_rc };
            let granted = value.as_string().is_some_and(|state| state == "granted");
            let action = {
                let mut inner = sensors.inner.borrow_mut();
                let action = inner.machine.on_prompt_result(granted);
                sync_permission(&inner);
                action
            };
            sensors.apply_action(action);
        });
        let weak_err = Rc::downgrade(&self.inner);
        let on_err = Closure::once_into_js(move |_error: JsValue| {
            let Some(inner_rc) = weak_err.upgrade() else {
                return;
            };
            let mut inner = inner_rc.borrow_mut();
            inner.machine.on_prompt_requires_gesture();
            sync_permission(&inner);
        });
        let js_promise: &JsPromise = promise.unchecked_ref();
        let _ = js_promise.then2(&on_ok, &on_err);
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

fn attach_listeners(inner: &mut WebMotionInner) {
    let Some(window) = web_sys::window() else {
        return;
    };
    if inner.motion_listener.is_none() {
        let queue = inner.input_queue.clone();
        let bridge_state = inner.bridge_state.clone();
        let listener = Closure::<dyn FnMut(web_sys::Event)>::new(move |event: web_sys::Event| {
            if !bridge_state.lock().is_ok_and(|state| state.enabled) {
                return;
            }
            let Some(motion) = event.dyn_ref::<web_sys::DeviceMotionEvent>() else {
                return;
            };
            let mut q = queue.lock().expect("input queue lock poisoned");
            if let Some(rate) = motion.rotation_rate() {
                let alpha = rate.alpha().unwrap_or(0.0);
                let beta = rate.beta().unwrap_or(0.0);
                let gamma = rate.gamma().unwrap_or(0.0);
                q.ensure_device(gyroscope_device_description());
                q.push_control(QueuedInputEvent {
                    device_id: GYROSCOPE_DEVICE_ID,
                    control_path: "Gyroscope/AngularVelocity".into(),
                    value: InputValue::Vector3(web_gyroscope_rad_per_sec(alpha, beta, gamma)),
                });
            }
            if let Some(accel) = motion.acceleration_including_gravity() {
                let x = accel.x().unwrap_or(0.0) as f32;
                let y = accel.y().unwrap_or(0.0) as f32;
                let z = accel.z().unwrap_or(0.0) as f32;
                q.ensure_device(accelerometer_device_description());
                q.push_control(QueuedInputEvent {
                    device_id: ACCELEROMETER_DEVICE_ID,
                    control_path: "Accelerometer/Acceleration".into(),
                    value: InputValue::Vector3(sanitize_vec3([x, y, z])),
                });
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
        let listener = Closure::<dyn FnMut(web_sys::Event)>::new(move |event: web_sys::Event| {
            if !bridge_state.lock().is_ok_and(|state| state.enabled) {
                return;
            }
            let Some(orientation) = event.dyn_ref::<web_sys::DeviceOrientationEvent>() else {
                return;
            };
            let (Some(alpha), Some(beta), Some(gamma)) = (orientation.alpha(), orientation.beta(), orientation.gamma())
            else {
                return;
            };
            let mut q = queue.lock().expect("input queue lock poisoned");
            q.ensure_device(attitude_sensor_device_description());
            q.push_control(QueuedInputEvent {
                device_id: ATTITUDE_SENSOR_DEVICE_ID,
                control_path: "AttitudeSensor/Attitude".into(),
                value: InputValue::Quaternion(web_attitude_quaternion(alpha, beta, gamma)),
            });
        });
        if window
            .add_event_listener_with_callback("deviceorientation", listener.as_ref().unchecked_ref())
            .is_ok()
        {
            inner.orientation_listener = Some(listener);
        }
    }
}

fn detach_listeners(inner: &mut WebMotionInner) {
    if let Some(window) = web_sys::window() {
        if let Some(listener) = inner.motion_listener.take() {
            let _ = window.remove_event_listener_with_callback("devicemotion", listener.as_ref().unchecked_ref());
        }
        if let Some(listener) = inner.orientation_listener.take() {
            let _ = window.remove_event_listener_with_callback("deviceorientation", listener.as_ref().unchecked_ref());
        }
    } else {
        inner.motion_listener = None;
        inner.orientation_listener = None;
    }
    let mut q = inner.input_queue.lock().expect("input queue lock poisoned");
    q.remove_device(GYROSCOPE_DEVICE_ID);
    q.remove_device(ACCELEROMETER_DEVICE_ID);
    q.remove_device(ATTITUDE_SENSOR_DEVICE_ID);
}
