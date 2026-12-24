use super::*;
use crate::InputDeviceId;
use crate::engine::InputState;
use crate::provider::{InputDeviceDescription, MockProvider, QueuedInputEvent};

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
            InputValue::Vector3([0.5, -1.0, 2.0]),
        ),
        (
            ACCELEROMETER,
            "Accelerometer/Acceleration",
            InputValue::Vector3([0.0, -9.75, 0.25]),
        ),
        (
            ATTITUDE,
            "AttitudeSensor/Attitude",
            InputValue::Quaternion([0.0, 0.6, 0.0, 0.8]),
        ),
    ]);
    let gyroscope = GyroscopeDevice::of(&input, &device(&input, GYROSCOPE)).unwrap();
    assert_eq!(gyroscope.angular_velocity(), Vec3::new(0.5, -1.0, 2.0));
    assert_eq!(gyroscope.name(), "Gyroscope");
    assert!(gyroscope.is_connected());
    assert_eq!(gyroscope.device().id(), GYROSCOPE);
    let accelerometer = AccelerometerDevice::of(&input, &device(&input, ACCELEROMETER)).unwrap();
    assert_eq!(accelerometer.acceleration(), Vec3::new(0.0, -9.75, 0.25));
    assert_eq!(accelerometer.name(), "Accelerometer");
    assert!(accelerometer.is_connected());
    assert_eq!(accelerometer.device().id(), ACCELEROMETER);
    let attitude = AttitudeSensorDevice::of(&input, &device(&input, ATTITUDE)).unwrap();
    assert_eq!(attitude.attitude(), Quat::from_xyzw(0.0, 0.6, 0.0, 0.8));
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
    assert_eq!(gyroscope.angular_velocity(), Vec3::ZERO);
    let accelerometer = AccelerometerDevice::of(&input, &device(&input, ACCELEROMETER)).unwrap();
    assert_eq!(accelerometer.acceleration(), Vec3::ZERO);
    let attitude = AttitudeSensorDevice::of(&input, &device(&input, ATTITUDE)).unwrap();
    assert_eq!(attitude.attitude(), Quat::IDENTITY);
}
