//! Android motion sensor backend over NDK `ASensorManager` (`libandroid.so`).
//!
//! Runs its own `ALooper` on a dedicated worker thread so sensor file
//! descriptors never attach to winit's main `ALooper` (which only dispatches
//! `android-activity`'s own idents and would otherwise spin and log errors).
//! Sensors stay disabled until the game opts in, and pause whenever the
//! activity suspends.

use std::ffi::{c_int, c_void};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use acacia_input_core::provider::{
    ACCELEROMETER_DEVICE_ID, ATTITUDE_SENSOR_DEVICE_ID, GYROSCOPE_DEVICE_ID, InputDeviceDescription, QueuedInputEvent,
};
use acacia_input_core::types::{InputValue, MotionSensorPermission};

use super::super::pen_and_sensors::sensors::{
    accelerometer_device_description, android_acceleration_mps2, android_rotation_vector_quaternion,
    attitude_sensor_device_description, ensure_device_in, gyroscope_device_description, sanitize_vec3,
};
use super::super::pen_and_sensors::{MotionSensorBackend, is_motion_sensor_device};

const ASENSOR_TYPE_ACCELEROMETER: c_int = 1;
const ASENSOR_TYPE_GYROSCOPE: c_int = 4;
const ASENSOR_TYPE_ROTATION_VECTOR: c_int = 11;
const ALOOPER_PREPARE_ALLOW_NON_CALLBACKS: c_int = 1;
const WORKER_LOOPER_IDENT: c_int = 1;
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
    fn ALooper_acquire(looper: *mut ALooper);
    fn ALooper_release(looper: *mut ALooper);
    fn ALooper_wake(looper: *mut ALooper);
    fn ALooper_pollOnce(
        timeout_millis: c_int,
        out_fd: *mut c_int,
        out_events: *mut c_int,
        out_data: *mut *mut c_void,
    ) -> c_int;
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

#[derive(Clone, Copy)]
struct SendManager(*mut ASensorManager);
// SAFETY: `ASensorManager_getInstance` returns the process singleton valid for
// the lifetime of the process across threads.
unsafe impl Send for SendManager {}

#[derive(Clone, Copy)]
struct SendSensor(*const ASensor);
// SAFETY: Default `ASensor` pointers returned by `ASensorManager` are immutable
// process-lifetime descriptors safe to pass across threads.
unsafe impl Send for SendSensor {}

#[derive(Clone, Copy)]
struct SendLooper(*mut ALooper);
// SAFETY: `ALooper_wake` is explicitly documented as thread-safe by the Android
// NDK; lifetime is refcounted via `ALooper_acquire` / `ALooper_release` under
// `WorkerControl::looper`.
unsafe impl Send for SendLooper {}

#[derive(Default)]
struct LatestAndroidSamples {
    gyro: Option<[f32; 3]>,
    accel: Option<[f32; 3]>,
    attitude: Option<[f32; 4]>,
}

struct WorkerControl {
    stop: AtomicBool,
    looper: Mutex<Option<SendLooper>>,
}

struct SensorWorker {
    control: Arc<WorkerControl>,
    handle: JoinHandle<()>,
}

pub(in super::super) struct AndroidMotionSensors {
    manager: SendManager,
    gyro: SendSensor,
    accel: SendSensor,
    rotation: SendSensor,
    samples: Arc<Mutex<LatestAndroidSamples>>,
    worker: Option<SensorWorker>,
    enabled: bool,
    paused: bool,
}

impl AndroidMotionSensors {
    pub(in super::super) fn new() -> Self {
        // SAFETY: `ASensorManager_getInstance` returns the process singleton
        // (or null on failure); `getDefaultSensor` accepts non-null manager.
        let (manager, gyro, accel, rotation) = unsafe {
            let manager = ASensorManager_getInstance();
            if manager.is_null() {
                (null_mut(), null(), null(), null())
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
            manager: SendManager(manager),
            gyro: SendSensor(gyro),
            accel: SendSensor(accel),
            rotation: SendSensor(rotation),
            samples: Arc::new(Mutex::new(LatestAndroidSamples::default())),
            worker: None,
            enabled: false,
            paused: false,
        }
    }

    pub(in super::super) fn has_any_sensor(&self) -> bool {
        !self.manager.0.is_null() && (!self.gyro.0.is_null() || !self.accel.0.is_null() || !self.rotation.0.is_null())
    }

    fn should_run(&self) -> bool {
        self.enabled && !self.paused && self.has_any_sensor()
    }

    fn sync_worker(&mut self) {
        if self.should_run() {
            self.start();
        } else {
            self.stop();
        }
    }

    fn start(&mut self) {
        if self.worker.is_some() || !self.should_run() {
            return;
        }
        let manager = self.manager;
        let gyro = self.gyro;
        let accel = self.accel;
        let rotation = self.rotation;
        let samples = self.samples.clone();
        let control = Arc::new(WorkerControl {
            stop: AtomicBool::new(false),
            looper: Mutex::new(None),
        });
        let worker_control = control.clone();
        let spawned = thread::Builder::new()
            .name("acacia-android-sensors".to_owned())
            .spawn(move || {
                run_sensor_worker(manager, gyro, accel, rotation, worker_control, samples);
            });
        match spawned {
            Ok(handle) => self.worker = Some(SensorWorker { control, handle }),
            Err(error) => tracing::warn!(%error, "Failed to spawn Android motion sensor thread"),
        }
    }

    fn stop(&mut self) {
        if let Some(worker) = self.worker.take() {
            worker.control.stop.store(true, Ordering::Release);
            if let Ok(guard) = worker.control.looper.lock()
                && let Some(looper) = *guard
            {
                // SAFETY: `looper` was acquired by the worker thread and cannot
                // be released while `worker.control.looper` is held.
                unsafe { ALooper_wake(looper.0) };
            }
            let _ = worker.handle.join();
        }
        if let Ok(mut latest) = self.samples.lock() {
            *latest = LatestAndroidSamples::default();
        }
    }
}

fn run_sensor_worker(
    manager: SendManager,
    gyro: SendSensor,
    accel: SendSensor,
    rotation: SendSensor,
    control: Arc<WorkerControl>,
    samples: Arc<Mutex<LatestAndroidSamples>>,
) {
    // SAFETY: Creates/fetches a private `ALooper` for this dedicated worker
    // thread, completely separate from winit's main thread looper.
    let looper = unsafe { ALooper_prepare(ALOOPER_PREPARE_ALLOW_NON_CALLBACKS) };
    if looper.is_null() {
        return;
    }
    {
        let Ok(mut guard) = control.looper.lock() else {
            return;
        };
        if control.stop.load(Ordering::Acquire) {
            return;
        }
        // SAFETY: Retaining `looper` so `stop()` can safely call `ALooper_wake`
        // until this thread takes it back out and calls `ALooper_release`.
        unsafe { ALooper_acquire(looper) };
        *guard = Some(SendLooper(looper));
    }

    // SAFETY: `manager` and `looper` are non-null and live for this scope.
    let queue = unsafe { ASensorManager_createEventQueue(manager.0, looper, WORKER_LOOPER_IDENT, None, null_mut()) };
    if !queue.is_null() {
        // SAFETY: `queue` is live and each non-null sensor pointer came from `manager`.
        unsafe {
            for sensor in [gyro.0, accel.0, rotation.0] {
                if !sensor.is_null() {
                    let _ = ASensorEventQueue_enableSensor(queue, sensor);
                    let _ = ASensorEventQueue_setEventRate(queue, sensor, SENSOR_EVENT_RATE_US);
                }
            }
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

        while !control.stop.load(Ordering::Acquire) {
            // SAFETY: Blocks sleeping on this worker thread's private looper
            // until either a sensor event arrives or `ALooper_wake` signals stop.
            unsafe {
                ALooper_pollOnce(-1, null_mut(), null_mut(), null_mut());
            }
            if control.stop.load(Ordering::Acquire) {
                break;
            }
            let mut batch = LatestAndroidSamples::default();
            loop {
                // SAFETY: `queue` is live and `buffer` has space for 32 events.
                let count = unsafe { ASensorEventQueue_getEvents(queue, buffer.as_mut_ptr(), buffer.len()) };
                if count <= 0 {
                    break;
                }
                for event in &buffer[..count as usize] {
                    // SAFETY: reading the float payload of an NDK sensor event;
                    // `ASensorData::f32s` is valid for all bit patterns.
                    let values = unsafe { event.data.f32s };
                    match event.sensor_type {
                        ASENSOR_TYPE_GYROSCOPE => {
                            batch.gyro = Some(sanitize_vec3([values[0], values[1], values[2]]));
                        }
                        ASENSOR_TYPE_ACCELEROMETER => {
                            batch.accel = Some(android_acceleration_mps2([values[0], values[1], values[2]]));
                        }
                        ASENSOR_TYPE_ROTATION_VECTOR => {
                            batch.attitude = Some(android_rotation_vector_quaternion(
                                values[0],
                                values[1],
                                values[2],
                                Some(values[3]),
                            ));
                        }
                        _ => {}
                    }
                }
            }
            if (batch.gyro.is_some() || batch.accel.is_some() || batch.attitude.is_some())
                && let Ok(mut latest) = samples.lock()
            {
                if let Some(gyro) = batch.gyro {
                    latest.gyro = Some(gyro);
                }
                if let Some(accel) = batch.accel {
                    latest.accel = Some(accel);
                }
                if let Some(attitude) = batch.attitude {
                    latest.attitude = Some(attitude);
                }
            }
        }

        // SAFETY: `queue` was created on `manager` by this thread and is destroyed
        // before exiting.
        unsafe {
            for sensor in [gyro.0, accel.0, rotation.0] {
                if !sensor.is_null() {
                    let _ = ASensorEventQueue_disableSensor(queue, sensor);
                }
            }
            let _ = ASensorManager_destroyEventQueue(manager.0, queue);
        }
    }

    let acquired = control.looper.lock().ok().and_then(|mut guard| guard.take());
    if let Some(acquired) = acquired {
        // SAFETY: Balances `ALooper_acquire` above; `control.looper` no longer
        // exposes this pointer to `stop()`.
        unsafe { ALooper_release(acquired.0) };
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
        self.sync_worker();
    }

    fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
        self.sync_worker();
    }

    fn permission(&self) -> MotionSensorPermission {
        if self.has_any_sensor() {
            MotionSensorPermission::Granted
        } else {
            MotionSensorPermission::Denied
        }
    }

    fn poll(&mut self, events: &mut Vec<QueuedInputEvent>, devices: &mut Vec<InputDeviceDescription>) {
        if !self.enabled {
            devices.retain(|device| !is_motion_sensor_device(device.id));
            return;
        }
        if !self.gyro.0.is_null() {
            ensure_device_in(devices, GYROSCOPE_DEVICE_ID, gyroscope_device_description);
        }
        if !self.accel.0.is_null() {
            ensure_device_in(devices, ACCELEROMETER_DEVICE_ID, accelerometer_device_description);
        }
        if !self.rotation.0.is_null() {
            ensure_device_in(devices, ATTITUDE_SENSOR_DEVICE_ID, attitude_sensor_device_description);
        }
        if self.paused {
            return;
        }
        let latest = match self.samples.lock() {
            Ok(mut guard) => std::mem::take(&mut *guard),
            Err(_) => return,
        };
        if let Some(gyro) = latest.gyro {
            events.push(QueuedInputEvent {
                device_id: GYROSCOPE_DEVICE_ID,
                control_path: "Gyroscope/AngularVelocity".into(),
                value: InputValue::Vector3(gyro.into()),
            });
        }
        if let Some(accel) = latest.accel {
            events.push(QueuedInputEvent {
                device_id: ACCELEROMETER_DEVICE_ID,
                control_path: "Accelerometer/Acceleration".into(),
                value: InputValue::Vector3(accel.into()),
            });
        }
        if let Some(attitude) = latest.attitude {
            events.push(QueuedInputEvent {
                device_id: ATTITUDE_SENSOR_DEVICE_ID,
                control_path: "AttitudeSensor/Attitude".into(),
                value: InputValue::Quaternion(attitude.into()),
            });
        }
    }
}
