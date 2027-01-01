//! Motion sensors read without an action map: a gyroscope, an accelerometer
//! and an attitude sensor, each a device of its own layout.

use acacia_core::{Quaternion, Vector3};

use crate::device::{InputDevice, InputDeviceLayout, InputLayouts};
use crate::{Input, InputValue};

/// The sensor `device` is, when its layout is or extends `layout`.
fn sensor(input: &Input, device: &InputDevice, layout: &InputDeviceLayout) -> Option<InputDevice> {
    device.is(input, layout).then(|| device.clone())
}

fn read(input: &Input, device: &InputDevice, path: &str) -> InputValue {
    let state = &input.state;
    state.validated_control_value(state.device_path_value(device.id(), path))
}

fn vector3(input: &Input, device: &InputDevice, path: &str) -> Vector3 {
    match read(input, device, path) {
        InputValue::Vector3(value) => value,
        _ => Vector3::ZERO,
    }
}

/// One gyroscope's reading in the latest frame.
#[derive(Clone)]
pub struct GyroscopeDevice<'a> {
    input: &'a Input,
    device: InputDevice,
}

impl<'a> GyroscopeDevice<'a> {
    /// The gyroscope `device` is, when its layout is or extends `Gyroscope`.
    pub fn of(input: &'a Input, device: &InputDevice) -> Option<Self> {
        sensor(input, device, &InputLayouts::GYROSCOPE).map(|device| Self { input, device })
    }

    pub fn device(&self) -> &InputDevice {
        &self.device
    }

    pub fn is_connected(&self) -> bool {
        self.device.is_connected(self.input)
    }

    pub fn name(&self) -> &str {
        self.device.name()
    }

    /// How fast the device turns about each axis, in radians per second.
    pub fn angular_velocity(&self) -> Vector3 {
        vector3(self.input, &self.device, "Gyroscope/AngularVelocity")
    }
}

/// One accelerometer's reading in the latest frame.
#[derive(Clone)]
pub struct AccelerometerDevice<'a> {
    input: &'a Input,
    device: InputDevice,
}

impl<'a> AccelerometerDevice<'a> {
    /// The accelerometer `device` is, when its layout is or extends
    /// `Accelerometer`.
    pub fn of(input: &'a Input, device: &InputDevice) -> Option<Self> {
        sensor(input, device, &InputLayouts::ACCELEROMETER).map(|device| Self { input, device })
    }

    pub fn device(&self) -> &InputDevice {
        &self.device
    }

    pub fn is_connected(&self) -> bool {
        self.device.is_connected(self.input)
    }

    pub fn name(&self) -> &str {
        self.device.name()
    }

    /// The device's acceleration along each axis, gravity included, in
    /// metres per second squared, using the reaction-to-gravity convention
    /// (`+9.81` along the upward axis at rest, matching Android).
    pub fn acceleration(&self) -> Vector3 {
        vector3(self.input, &self.device, "Accelerometer/Acceleration")
    }
}

/// One attitude sensor's reading in the latest frame.
#[derive(Clone)]
pub struct AttitudeSensorDevice<'a> {
    input: &'a Input,
    device: InputDevice,
}

impl<'a> AttitudeSensorDevice<'a> {
    /// The attitude sensor `device` is, when its layout is or extends
    /// `AttitudeSensor`.
    pub fn of(input: &'a Input, device: &InputDevice) -> Option<Self> {
        sensor(input, device, &InputLayouts::ATTITUDE_SENSOR).map(|device| Self { input, device })
    }

    pub fn device(&self) -> &InputDevice {
        &self.device
    }

    pub fn is_connected(&self) -> bool {
        self.device.is_connected(self.input)
    }

    pub fn name(&self) -> &str {
        self.device.name()
    }

    /// The device's orientation in space.
    pub fn attitude(&self) -> Quaternion {
        match read(self.input, &self.device, "AttitudeSensor/Attitude") {
            InputValue::Quaternion(value) => value,
            _ => Quaternion::IDENTITY,
        }
    }
}

// Without `action-maps` no layout files load, so no device is a sensor.
#[cfg(all(test, feature = "action-maps"))]
#[path = "tests/motion.rs"]
mod tests;
