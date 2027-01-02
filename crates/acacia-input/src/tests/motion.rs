use super::*;
use crate::InputDeviceId;
use crate::engine::InputState;
use crate::provider::{InputDeviceDescription, MockProvider, QueuedInputEvent};
use acacia_core::{Quaternion, Vector3};

const GYROSCOPE: InputDeviceId = InputDeviceId(40);
const ACCELEROMETER: InputDeviceId = InputDeviceId(41);
const ATTITUDE: InputDeviceId = InputDeviceId(42);

fn sensor_input(events: &[(InputDeviceId, &str, InputValue)]) -> Input {
    let mut devices = Vec::new();
    for (id, layout) in [
        (GYROSCOPE, "Gyroscope"),
        (ACCELEROMETER, "Accelerometer"),
        (ATTITUDE, "AttitudeSensor"),
    ] {
        devices.push(InputDeviceDescription {
            id,
            layout: layout.into(),
            name: layout.to_owned(),
            platform_user: None,
            controls: Vec::new(),
        });
    }
    let mut provider = MockProvider::with_devices(devices);
    for (device, path, value) in events {
        provider.enqueue(QueuedInputEvent {
            device_id: *device,
            control_path: (*path).to_owned().into(),
            value: value.clone(),
        });
    }
    let mut state = InputState::new();
    state.set_provider(Box::new(provider));
    state.poll_tick(0.25).unwrap();
    state.into_input()
}

fn device(input: &Input, id: InputDeviceId) -> InputDevice {
    input.devices().into_iter().find(|device| device.id() == id).unwrap()
}

#[test]
fn each_sensor_reads_its_own_layout_only() {
    let input = sensor_input(&[
        (
            GYROSCOPE,
            "Gyroscope/AngularVelocity",
            InputValue::Vector3(Vector3::new(0.5, -1.0, 2.0)),
        ),
        (
            ACCELEROMETER,
            "Accelerometer/Acceleration",
            InputValue::Vector3(Vector3::new(0.0, -9.75, 0.25)),
        ),
        (
            ATTITUDE,
            "AttitudeSensor/Attitude",
            InputValue::Quaternion(Quaternion::new(0.0, 0.6, 0.0, 0.8)),
        ),
    ]);
    let gyroscope = GyroscopeDevice::of(&input, &device(&input, GYROSCOPE)).unwrap();
    assert_eq!(gyroscope.angular_velocity(), Vector3::new(0.5, -1.0, 2.0));
    assert_eq!(gyroscope.name(), "Gyroscope");
    assert!(gyroscope.is_connected());
    assert_eq!(gyroscope.device().id(), GYROSCOPE);
    let accelerometer = AccelerometerDevice::of(&input, &device(&input, ACCELEROMETER)).unwrap();
    assert_eq!(accelerometer.acceleration(), Vector3::new(0.0, -9.75, 0.25));
    assert_eq!(accelerometer.name(), "Accelerometer");
    assert!(accelerometer.is_connected());
    assert_eq!(accelerometer.device().id(), ACCELEROMETER);
    let attitude = AttitudeSensorDevice::of(&input, &device(&input, ATTITUDE)).unwrap();
    assert_eq!(attitude.attitude(), Quaternion::new(0.0, 0.6, 0.0, 0.8));
    assert_eq!(attitude.name(), "AttitudeSensor");
    assert!(attitude.is_connected());
    assert_eq!(attitude.device().id(), ATTITUDE);

    assert!(GyroscopeDevice::of(&input, &device(&input, ACCELEROMETER)).is_none());
    assert!(AccelerometerDevice::of(&input, &device(&input, ATTITUDE)).is_none());
    assert!(AttitudeSensorDevice::of(&input, &device(&input, GYROSCOPE)).is_none());
}

#[test]
fn an_unreported_sensor_reads_at_rest() {
    let input = sensor_input(&[]);
    let gyroscope = GyroscopeDevice::of(&input, &device(&input, GYROSCOPE)).unwrap();
    assert_eq!(gyroscope.angular_velocity(), Vector3::ZERO);
    let accelerometer = AccelerometerDevice::of(&input, &device(&input, ACCELEROMETER)).unwrap();
    assert_eq!(accelerometer.acceleration(), Vector3::ZERO);
    let attitude = AttitudeSensorDevice::of(&input, &device(&input, ATTITUDE)).unwrap();
    assert_eq!(attitude.attitude(), Quaternion::IDENTITY);
}

#[derive(Default)]
struct RecordingSensorState {
    enabled_calls: Vec<bool>,
    active_listeners: usize,
    permission: crate::MotionSensorPermission,
    devices: Vec<InputDeviceDescription>,
}

struct RecordingSensorProvider {
    shared: std::sync::Arc<std::sync::Mutex<RecordingSensorState>>,
    devices: Vec<InputDeviceDescription>,
}

impl RecordingSensorProvider {
    fn new(
        permission: crate::MotionSensorPermission,
    ) -> (Self, std::sync::Arc<std::sync::Mutex<RecordingSensorState>>) {
        let shared = std::sync::Arc::new(std::sync::Mutex::new(RecordingSensorState {
            permission,
            ..Default::default()
        }));
        (
            Self {
                shared: shared.clone(),
                devices: Vec::new(),
            },
            shared,
        )
    }
}

impl crate::InputProvider for RecordingSensorProvider {
    fn poll(
        &mut self,
        _events: &mut Vec<crate::RawInputEvent>,
        _text: &mut Vec<crate::raw::TextInputEvent>,
        _controls: &mut crate::ControlPathInterner,
    ) {
        self.devices = self.shared.lock().unwrap().devices.clone();
    }

    fn devices(&self) -> &[InputDeviceDescription] {
        &self.devices
    }

    fn set_haptics(&mut self, _device_id: InputDeviceId, _low: f32, _high: f32, _duration_secs: f32) {}
    fn stop_haptics(&mut self, _device_id: InputDeviceId) {}

    fn set_motion_sensors_enabled(&mut self, enabled: bool) {
        let mut shared = self.shared.lock().unwrap();
        shared.enabled_calls.push(enabled);
        if enabled && shared.permission == crate::MotionSensorPermission::Granted {
            shared.active_listeners = 3;
            shared.devices = vec![InputDeviceDescription {
                id: GYROSCOPE,
                layout: "Gyroscope".into(),
                name: "Gyroscope".into(),
                platform_user: None,
                controls: Vec::new(),
            }];
        } else {
            shared.active_listeners = 0;
            shared.devices.clear();
        }
        self.devices = shared.devices.clone();
    }

    fn motion_sensor_permission(&self) -> Option<crate::MotionSensorPermission> {
        Some(self.shared.lock().unwrap().permission)
    }
}

#[test]
fn motion_sensors_start_disabled_and_stop_listeners_when_disabled() {
    let (provider, shared) = RecordingSensorProvider::new(crate::MotionSensorPermission::Granted);
    let mut state = InputState::new();
    state.set_provider(Box::new(provider));
    let mut input = state.into_input();

    assert!(!input.motion_sensors_enabled());
    assert_eq!(input.motion_sensor_permission(), crate::MotionSensorPermission::Granted);
    assert!(input.devices().is_empty());

    input.set_motion_sensors_enabled(true);
    assert!(input.motion_sensors_enabled());
    InputState::of_mut(&mut input).poll_tick(0.016).unwrap();
    assert_eq!(shared.lock().unwrap().active_listeners, 3);
    assert_eq!(input.devices().len(), 1);

    input.set_motion_sensors_enabled(false);
    assert!(!input.motion_sensors_enabled());
    InputState::of_mut(&mut input).poll_tick(0.016).unwrap();
    assert_eq!(shared.lock().unwrap().active_listeners, 0);
    assert!(input.devices().is_empty());
    assert_eq!(shared.lock().unwrap().enabled_calls, vec![true, false]);
}

#[derive(Clone, Default)]
struct WarnCounter(std::sync::Arc<std::sync::Mutex<Vec<String>>>);

impl tracing::Subscriber for WarnCounter {
    fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
        *metadata.level() <= tracing::Level::WARN
    }
    fn new_span(&self, _span: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }
    fn record(&self, _span: &tracing::span::Id, _values: &tracing::span::Record<'_>) {}
    fn record_follows_from(&self, _span: &tracing::span::Id, _follows: &tracing::span::Id) {}
    fn event(&self, event: &tracing::Event<'_>) {
        struct Msg(String);
        impl tracing::field::Visit for Msg {
            fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
                if field.name() == "message" {
                    self.0 = format!("{value:?}");
                }
            }
        }
        let mut msg = Msg(String::new());
        event.record(&mut msg);
        self.0.lock().unwrap().push(msg.0);
    }
    fn enter(&self, _span: &tracing::span::Id) {}
    fn exit(&self, _span: &tracing::span::Id) {}
}

#[test]
fn platform_without_motion_sensors_reports_denied_and_warns_once() {
    let counter = WarnCounter::default();
    let mut input = Input::new();
    acacia_tracing_test_support::with_subscriber(counter.clone(), || {
        assert!(!input.motion_sensors_enabled());
        assert_eq!(input.motion_sensor_permission(), crate::MotionSensorPermission::Denied);
        // Enabling before the first poll holds the request without warning yet.
        input.set_motion_sensors_enabled(true);
        assert!(input.motion_sensors_enabled());
        assert!(counter.0.lock().unwrap().is_empty());

        // First poll observes no motion-sensor provider and logs once.
        InputState::of_mut(&mut input).poll_tick(0.016).unwrap();
        assert_eq!(input.motion_sensor_permission(), crate::MotionSensorPermission::Denied);
        assert_eq!(counter.0.lock().unwrap().len(), 1);

        // Subsequent enables and polls do not repeat the warning.
        input.set_motion_sensors_enabled(true);
        InputState::of_mut(&mut input).poll_tick(0.016).unwrap();
    });
    assert_eq!(counter.0.lock().unwrap().len(), 1);
}

#[test]
fn startup_enable_forwards_to_later_providers_without_false_warning() {
    let counter = WarnCounter::default();
    acacia_tracing_test_support::with_subscriber(counter.clone(), || {
        // add_provider path (e.g. PendingInputProviders drained on first input_poll).
        let mut state = InputState::new();
        state.add_provider(Box::new(MockProvider::with_keyboard_and_mouse()));
        state.set_motion_sensors_enabled(true);
        assert!(counter.0.lock().unwrap().is_empty());

        let (provider, shared) = RecordingSensorProvider::new(crate::MotionSensorPermission::Granted);
        state.add_provider(Box::new(provider));
        assert_eq!(shared.lock().unwrap().enabled_calls, vec![true]);
        assert_eq!(shared.lock().unwrap().active_listeners, 3);
        state.poll_tick(0.016).unwrap();
        assert!(counter.0.lock().unwrap().is_empty());

        // set_provider path also forwards the already-enabled state.
        let (replacement, replacement_shared) = RecordingSensorProvider::new(crate::MotionSensorPermission::Granted);
        state.set_provider(Box::new(replacement));
        assert_eq!(replacement_shared.lock().unwrap().enabled_calls, vec![true]);
        assert_eq!(replacement_shared.lock().unwrap().active_listeners, 3);
        state.poll_tick(0.016).unwrap();
        assert!(counter.0.lock().unwrap().is_empty());

        // PendingInputProviders drained on the first input_poll also receives
        // startup enablement without logging a false unavailability warning.
        let mut app = acacia_app::App::new();
        app.add_resource(acacia_app::engine::TimeState::new().into_time());
        let mut startup_input = Input::new();
        startup_input.set_motion_sensors_enabled(true);
        app.add_resource(startup_input);
        let (pending_provider, pending_shared) = RecordingSensorProvider::new(crate::MotionSensorPermission::Granted);
        app.add_resource(crate::provider::PendingInputProviders(vec![Box::new(pending_provider)]));
        app.add_event::<crate::InputDeviceChange>();
        app.add_event::<crate::ControlSchemeChanged>();
        app.add_event::<crate::InputUnpairedDeviceUse>();
        app.add_event::<crate::InputRebindFinished>();
        app.add_event::<crate::ActionEvent>();
        app.add_system(acacia_ecs::Phase::EarlyUpdate, crate::plugin::input_poll);
        app.update();
        assert_eq!(pending_shared.lock().unwrap().enabled_calls, vec![true]);
        assert_eq!(pending_shared.lock().unwrap().active_listeners, 3);
        assert!(counter.0.lock().unwrap().is_empty());
    });
}
