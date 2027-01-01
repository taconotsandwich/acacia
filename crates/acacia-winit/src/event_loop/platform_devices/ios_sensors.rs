//! iOS motion sensor backend using thin `objc2` calls against `CoreMotion`.
//!
//! Sensors stay disabled until the game opts in; disabling stops
//! `CMMotionManager` updates and disconnects the sensor devices.

use acacia_input_core::provider::{
    ACCELEROMETER_DEVICE_ID, ATTITUDE_SENSOR_DEVICE_ID, GYROSCOPE_DEVICE_ID, InputDeviceDescription, QueuedInputEvent,
};
use acacia_input_core::types::{InputValue, MotionSensorPermission};
use objc2::encode::{Encode, Encoding, RefEncode};
use objc2::msg_send;
use objc2::rc::autoreleasepool;
use objc2::runtime::{AnyClass, AnyObject};

use super::super::pen_and_sensors::sensors::{
    accelerometer_device_description, attitude_sensor_device_description, ensure_device_in,
    gyroscope_device_description, ios_acceleration_mps2, normalize_quaternion, sanitize_vec3,
};
use super::super::pen_and_sensors::{MotionSensorBackend, is_motion_sensor_device};

#[link(name = "CoreMotion", kind = "framework")]
unsafe extern "C" {}

#[repr(C)]
#[derive(Clone, Copy)]
struct CmRotationRate {
    x: f64,
    y: f64,
    z: f64,
}

// SAFETY: `CMRotationRate` is `struct { double x; double y; double z; }` in CoreMotion.
unsafe impl Encode for CmRotationRate {
    const ENCODING: Encoding = Encoding::Struct("?", &[f64::ENCODING, f64::ENCODING, f64::ENCODING]);
}
// SAFETY: `RefEncode` matches `Encode`.
unsafe impl RefEncode for CmRotationRate {
    const ENCODING_REF: Encoding = Encoding::Pointer(&Self::ENCODING);
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CmAcceleration {
    x: f64,
    y: f64,
    z: f64,
}

// SAFETY: `CMAcceleration` is `struct { double x; double y; double z; }` in CoreMotion.
unsafe impl Encode for CmAcceleration {
    const ENCODING: Encoding = Encoding::Struct("?", &[f64::ENCODING, f64::ENCODING, f64::ENCODING]);
}
// SAFETY: `RefEncode` matches `Encode`.
unsafe impl RefEncode for CmAcceleration {
    const ENCODING_REF: Encoding = Encoding::Pointer(&Self::ENCODING);
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CmQuaternion {
    x: f64,
    y: f64,
    z: f64,
    w: f64,
}

// SAFETY: `CMQuaternion` is `struct { double x, y, z, w; }` in CoreMotion.
unsafe impl Encode for CmQuaternion {
    const ENCODING: Encoding = Encoding::Struct("?", &[f64::ENCODING, f64::ENCODING, f64::ENCODING, f64::ENCODING]);
}
// SAFETY: `RefEncode` matches `Encode`.
unsafe impl RefEncode for CmQuaternion {
    const ENCODING_REF: Encoding = Encoding::Pointer(&Self::ENCODING);
}

pub(in super::super) struct IosMotionSensors {
    manager: *mut AnyObject,
    available: bool,
    enabled: bool,
    paused: bool,
    running: bool,
}

// SAFETY: `CMMotionManager` supports pull reads of `deviceMotion` and all
// access here is serialized by the `WinitInputQueue` mutex.
unsafe impl Send for IosMotionSensors {}

impl IosMotionSensors {
    pub(in super::super) fn new() -> Self {
        let Some(class) = AnyClass::get(c"CMMotionManager") else {
            return Self {
                manager: std::ptr::null_mut(),
                available: false,
                enabled: false,
                paused: false,
                running: false,
            };
        };
        // SAFETY: `[[CMMotionManager alloc] init]` creates a retained instance
        // released in `Drop`; `isDeviceMotionAvailable` returns `BOOL`.
        let (manager, available) = unsafe {
            let alloc: *mut AnyObject = msg_send![class, alloc];
            let manager: *mut AnyObject = if alloc.is_null() {
                std::ptr::null_mut()
            } else {
                msg_send![alloc, init]
            };
            let available: bool = if manager.is_null() {
                false
            } else {
                msg_send![manager, isDeviceMotionAvailable]
            };
            (manager, available)
        };
        Self {
            manager,
            available,
            enabled: false,
            paused: false,
            running: false,
        }
    }

    pub(in super::super) fn is_available(&self) -> bool {
        self.available && !self.manager.is_null()
    }

    fn sync_updates(&mut self) {
        let should_run = self.enabled && !self.paused && self.available && !self.manager.is_null();
        if should_run && !self.running {
            // SAFETY: `self.manager` is a live retained `CMMotionManager`.
            unsafe {
                let interval: f64 = 1.0 / 60.0;
                let _: () = msg_send![self.manager, setDeviceMotionUpdateInterval: interval];
                let _: () = msg_send![self.manager, startDeviceMotionUpdates];
            }
            self.running = true;
        } else if !should_run && self.running {
            self.stop_updates();
        }
    }

    fn stop_updates(&mut self) {
        if self.running && !self.manager.is_null() {
            // SAFETY: `self.manager` is a live retained `CMMotionManager`.
            unsafe {
                let _: () = msg_send![self.manager, stopDeviceMotionUpdates];
            }
        }
        self.running = false;
    }
}

impl Drop for IosMotionSensors {
    fn drop(&mut self) {
        self.stop_updates();
        if !self.manager.is_null() {
            // SAFETY: balances the `+1` retain from `alloc`/`init`.
            unsafe {
                let _: () = msg_send![self.manager, release];
            }
            self.manager = std::ptr::null_mut();
        }
    }
}

impl MotionSensorBackend for IosMotionSensors {
    fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        self.sync_updates();
    }

    fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
        self.sync_updates();
    }

    fn permission(&self) -> MotionSensorPermission {
        if self.available {
            MotionSensorPermission::Granted
        } else {
            MotionSensorPermission::Denied
        }
    }

    fn poll(&mut self, events: &mut Vec<QueuedInputEvent>, devices: &mut Vec<InputDeviceDescription>) {
        if !self.enabled || self.manager.is_null() {
            devices.retain(|device| !is_motion_sensor_device(device.id));
            return;
        }
        ensure_device_in(devices, GYROSCOPE_DEVICE_ID, gyroscope_device_description);
        ensure_device_in(devices, ACCELEROMETER_DEVICE_ID, accelerometer_device_description);
        ensure_device_in(devices, ATTITUDE_SENSOR_DEVICE_ID, attitude_sensor_device_description);
        if !self.running {
            return;
        }
        autoreleasepool(|_| {
            // SAFETY: `self.manager` is a live `CMMotionManager`; `deviceMotion`
            // returns an autoreleased `CMDeviceMotion*` or null before first sample.
            unsafe {
                let motion: *mut AnyObject = msg_send![self.manager, deviceMotion];
                if motion.is_null() {
                    return;
                }
                let rate: CmRotationRate = msg_send![motion, rotationRate];
                let user_acc: CmAcceleration = msg_send![motion, userAcceleration];
                let gravity: CmAcceleration = msg_send![motion, gravity];
                events.push(QueuedInputEvent {
                    device_id: GYROSCOPE_DEVICE_ID,
                    control_path: "Gyroscope/AngularVelocity".into(),
                    value: InputValue::Vector3(sanitize_vec3([rate.x as f32, rate.y as f32, rate.z as f32]).into()),
                });
                events.push(QueuedInputEvent {
                    device_id: ACCELEROMETER_DEVICE_ID,
                    control_path: "Accelerometer/Acceleration".into(),
                    value: InputValue::Vector3(
                        ios_acceleration_mps2([user_acc.x, user_acc.y, user_acc.z], [gravity.x, gravity.y, gravity.z])
                            .into(),
                    ),
                });
                let attitude: *mut AnyObject = msg_send![motion, attitude];
                if !attitude.is_null() {
                    let q: CmQuaternion = msg_send![attitude, quaternion];
                    events.push(QueuedInputEvent {
                        device_id: ATTITUDE_SENSOR_DEVICE_ID,
                        control_path: "AttitudeSensor/Attitude".into(),
                        value: InputValue::Quaternion(
                            normalize_quaternion([q.x as f32, q.y as f32, q.z as f32, q.w as f32]).into(),
                        ),
                    });
                }
            }
        });
    }
}
