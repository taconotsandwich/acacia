//! Android motion sensor backend over NDK `ASensorManager` (`libandroid.so`).
//!
//! Sensors stay disabled until the game opts in; disabling disables each
//! sensor and destroys the event queue so no listener remains active.

use std::ffi::{c_int, c_void};
use std::ptr::null_mut;

use acacia_input_core::provider::{InputDeviceDescription, QueuedInputEvent};
use acacia_input_core::types::{InputValue, MotionSensorPermission};

use super::super::pen_and_sensors::{
    ACCELEROMETER_DEVICE_ID, ATTITUDE_SENSOR_DEVICE_ID, GYROSCOPE_DEVICE_ID, MotionSensorBackend,
    accelerometer_device_description, android_rotation_vector_quaternion, attitude_sensor_device_description,
    gyroscope_device_description, sanitize_vec3,
};

const ASENSOR_TYPE_ACCELEROMETER: c_int = 1;
const ASENSOR_TYPE_GYROSCOPE: c_int = 4;
const ASENSOR_TYPE_ROTATION_VECTOR: c_int = 11;
const ALOOPER_PREPARE_ALLOW_NON_CALLBACKS: c_int = 1;
const SENSOR_EVENT_RATE_US: i32 = 16_666;

#[repr(C)]
struct ASensorManager {
    _private: [u8; 0],
}

#[repr(C)]
struct ASensor {
    _private: [u8; 0],
}

#[repr(C)]
struct ASensorEventQueue {
    _private: [u8; 0],
}

#[repr(C)]
struct ALooper {
    _private: [u8; 0],
}

#[repr(C)]
#[derive(Clone, Copy)]
union ASensorData {
    f32s: [f32; 16],
    _u64s: [u64; 8],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct ASensorEvent {
    version: i32,
    sensor: i32,
    sensor_type: i32,
    reserved0: i32,
    timestamp: i64,
    data: ASensorData,
    flags: u32,
    reserved1: [i32; 3],
}

#[link(name = "android")]
unsafe extern "C" {
    fn ALooper_prepare(opts: c_int) -> *mut ALooper;
    fn ASensorManager_getInstance() -> *mut ASensorManager;
    fn ASensorManager_getDefaultSensor(manager: *mut ASensorManager, sensor_type: c_int) -> *const ASensor;
    fn ASensorManager_createEventQueue(
        manager: *mut ASensorManager,
        looper: *mut ALooper,
        ident: c_int,
        callback: Option<unsafe extern "C" fn(c_int, c_int, *mut c_void) -> c_int>,
        data: *mut c_void,
    ) -> *mut ASensorEventQueue;
    fn ASensorManager_destroyEventQueue(manager: *mut ASensorManager, queue: *mut ASensorEventQueue) -> c_int;
    fn ASensorEventQueue_enableSensor(queue: *mut ASensorEventQueue, sensor: *const ASensor) -> c_int;
    fn ASensorEventQueue_disableSensor(queue: *mut ASensorEventQueue, sensor: *const ASensor) -> c_int;
    fn ASensorEventQueue_setEventRate(queue: *mut ASensorEventQueue, sensor: *const ASensor, usec: i32) -> c_int;
    fn ASensorEventQueue_getEvents(queue: *mut ASensorEventQueue, events: *mut ASensorEvent, count: usize) -> isize;
}

pub(in super::super) struct AndroidMotionSensors {
    manager: *mut ASensorManager,
    gyro: *const ASensor,
    accel: *const ASensor,
    rotation: *const ASensor,
    queue: *mut ASensorEventQueue,
    enabled: bool,
}

// SAFETY: `ASensorManager`, `ASensor`, and `ASensorEventQueue` handles are
// accessed exclusively while holding the `WinitInputQueue` mutex.
unsafe impl Send for AndroidMotionSensors {}

impl AndroidMotionSensors {
    pub(in super::super) fn new() -> Self {
        // SAFETY: `ASensorManager_getInstance` returns the process singleton
        // (or null on failure); `getDefaultSensor` accepts non-null manager.
        let (manager, gyro, accel, rotation) = unsafe {
            let manager = ASensorManager_getInstance();
            if manager.is_null() {
                (null_mut(), std::ptr::null(), std::ptr::null(), std::ptr::null())
            } else {
                (
                    manager,
                    ASensorManager_getDefaultSensor(manager, ASENSOR_TYPE_GYROSCOPE),
                    ASensorManager_getDefaultSensor(manager, ASENSOR_TYPE_ACCELEROMETER),
                    ASensorManager_getDefaultSensor(manager, ASENSOR_TYPE_ROTATION_VECTOR),
                )
            }
        };
        Self {
            manager,
            gyro,
            accel,
            rotation,
            queue: null_mut(),
            enabled: false,
        }
    }

    pub(in super::super) fn has_any_sensor(&self) -> bool {
        !self.manager.is_null() && (!self.gyro.is_null() || !self.accel.is_null() || !self.rotation.is_null())
    }

    fn start(&mut self) {
        if !self.queue.is_null() || !self.has_any_sensor() {
            return;
        }
        // SAFETY: `ALooper_prepare` returns or creates the calling thread's
        // looper; `createEventQueue` returns a queue owned until destroyed.
        unsafe {
            let looper = ALooper_prepare(ALOOPER_PREPARE_ALLOW_NON_CALLBACKS);
            if looper.is_null() {
                return;
            }
            let queue = ASensorManager_createEventQueue(self.manager, looper, 0, None, null_mut());
            if queue.is_null() {
                return;
            }
            for sensor in [self.gyro, self.accel, self.rotation] {
                if !sensor.is_null() {
                    let _ = ASensorEventQueue_enableSensor(queue, sensor);
                    let _ = ASensorEventQueue_setEventRate(queue, sensor, SENSOR_EVENT_RATE_US);
                }
            }
            self.queue = queue;
        }
    }

    fn stop(&mut self) {
        if self.queue.is_null() {
            return;
        }
        // SAFETY: `self.queue` was created by `ASensorManager_createEventQueue`
        // on `self.manager` and is nulled immediately after destruction.
        unsafe {
            for sensor in [self.gyro, self.accel, self.rotation] {
                if !sensor.is_null() {
                    let _ = ASensorEventQueue_disableSensor(self.queue, sensor);
                }
            }
            let _ = ASensorManager_destroyEventQueue(self.manager, self.queue);
        }
        self.queue = null_mut();
    }
}

impl Drop for AndroidMotionSensors {
    fn drop(&mut self) {
        self.stop();
    }
}

impl MotionSensorBackend for AndroidMotionSensors {
    fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if enabled {
            self.start();
        } else {
            self.stop();
        }
    }

    fn permission(&self) -> MotionSensorPermission {
        if self.has_any_sensor() {
            MotionSensorPermission::Granted
        } else {
            MotionSensorPermission::Denied
        }
    }

    fn poll(&mut self, events: &mut Vec<QueuedInputEvent>, devices: &mut Vec<InputDeviceDescription>) {
        if !self.enabled || self.queue.is_null() {
            devices.retain(|device| {
                !matches!(
                    device.id,
                    GYROSCOPE_DEVICE_ID | ACCELEROMETER_DEVICE_ID | ATTITUDE_SENSOR_DEVICE_ID
                )
            });
            return;
        }
        let ensure = |devices: &mut Vec<InputDeviceDescription>, desc: InputDeviceDescription| {
            if !devices.iter().any(|existing| existing.id == desc.id) {
                devices.push(desc);
            }
        };
        if !self.gyro.is_null() {
            ensure(devices, gyroscope_device_description());
        }
        if !self.accel.is_null() {
            ensure(devices, accelerometer_device_description());
        }
        if !self.rotation.is_null() {
            ensure(devices, attitude_sensor_device_description());
        }

        let mut buffer = [ASensorEvent {
            version: 0,
            sensor: 0,
            sensor_type: 0,
            reserved0: 0,
            timestamp: 0,
            data: ASensorData { f32s: [0.0; 16] },
            flags: 0,
            reserved1: [0; 3],
        }; 32];
        loop {
            // SAFETY: `self.queue` is live and `buffer` has space for 32 events.
            let count = unsafe { ASensorEventQueue_getEvents(self.queue, buffer.as_mut_ptr(), buffer.len()) };
            if count <= 0 {
                break;
            }
            for event in &buffer[..count as usize] {
                // SAFETY: reading the float payload of an NDK sensor event;
                // `ASensorData::f32s` is valid for all bit patterns.
                let values = unsafe { event.data.f32s };
                match event.sensor_type {
                    ASENSOR_TYPE_GYROSCOPE => events.push(QueuedInputEvent {
                        device_id: GYROSCOPE_DEVICE_ID,
                        control_path: "Gyroscope/AngularVelocity".into(),
                        value: InputValue::Vector3(sanitize_vec3([values[0], values[1], values[2]])),
                    }),
                    ASENSOR_TYPE_ACCELEROMETER => events.push(QueuedInputEvent {
                        device_id: ACCELEROMETER_DEVICE_ID,
                        control_path: "Accelerometer/Acceleration".into(),
                        value: InputValue::Vector3(sanitize_vec3([values[0], values[1], values[2]])),
                    }),
                    ASENSOR_TYPE_ROTATION_VECTOR => events.push(QueuedInputEvent {
                        device_id: ATTITUDE_SENSOR_DEVICE_ID,
                        control_path: "AttitudeSensor/Attitude".into(),
                        value: InputValue::Quaternion(android_rotation_vector_quaternion(
                            values[0],
                            values[1],
                            values[2],
                            Some(values[3]),
                        )),
                    }),
                    _ => {}
                }
            }
        }
    }
}
