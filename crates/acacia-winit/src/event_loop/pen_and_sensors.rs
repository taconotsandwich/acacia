//! Pure pen and motion sensor device descriptors, decoding helpers, and
//! browser permission state machine.
//!
//! All conversion and state-machine logic lives here without platform-gated
//! dependencies so host unit tests exercise every platform's decoding rules.

#[cfg(any(target_os = "android", target_os = "ios", test))]
use std::f32::consts::FRAC_PI_2;

use acacia_input_core::control_path::InputDeviceId;
#[cfg(any(
    target_arch = "wasm32",
    target_os = "windows",
    target_os = "android",
    target_os = "ios",
    test
))]
use acacia_input_core::provider::ControlInfo;
use acacia_input_core::provider::{InputDeviceDescription, QueuedInputEvent};
use acacia_input_core::types::MotionSensorPermission;
#[cfg(any(
    target_arch = "wasm32",
    target_os = "windows",
    target_os = "android",
    target_os = "ios",
    test
))]
use acacia_input_core::types::{InputControlBindingKind, InputValue, InputValueKind};

/// Device identities owned by [`super::input::WinitInputProvider`].
/// `0` is Keyboard and `1` is Mouse; `100+` belong to gamepads.
#[cfg(any(
    target_arch = "wasm32",
    target_os = "windows",
    target_os = "android",
    target_os = "ios",
    test
))]
pub(super) const PEN_DEVICE_ID: InputDeviceId = InputDeviceId(2);
pub(super) const GYROSCOPE_DEVICE_ID: InputDeviceId = InputDeviceId(3);
pub(super) const ACCELEROMETER_DEVICE_ID: InputDeviceId = InputDeviceId(4);
pub(super) const ATTITUDE_SENSOR_DEVICE_ID: InputDeviceId = InputDeviceId(5);

/// Standard gravity in metres per second squared, for converting CoreMotion
/// g-force readings to m/s^2.
#[cfg(any(target_os = "ios", test))]
const STANDARD_GRAVITY_MPS2: f64 = 9.80665;

/// Platform motion sensor controller owned by [`super::input::WinitInputQueue`].
pub(super) trait MotionSensorBackend: Send {
    fn set_enabled(&mut self, enabled: bool);
    fn permission(&self) -> MotionSensorPermission;
    fn poll(&mut self, events: &mut Vec<QueuedInputEvent>, devices: &mut Vec<InputDeviceDescription>);
}

#[cfg(any(
    target_arch = "wasm32",
    target_os = "windows",
    target_os = "android",
    target_os = "ios",
    test
))]
pub(super) fn pen_device_description() -> InputDeviceDescription {
    InputDeviceDescription {
        id: PEN_DEVICE_ID,
        layout: "Pen".into(),
        name: "Pen".to_string(),
        platform_user: None,
        controls: vec![
            ControlInfo::typed("Position", InputControlBindingKind::None, InputValueKind::Vector2),
            ControlInfo::new("Tip", InputControlBindingKind::Button),
            ControlInfo::new("Pressure", InputControlBindingKind::Axis),
            ControlInfo::new("Tilt", InputControlBindingKind::Vector2),
            ControlInfo::new("Twist", InputControlBindingKind::Axis),
            ControlInfo::new("Eraser", InputControlBindingKind::Button),
            ControlInfo::new("FirstBarrel", InputControlBindingKind::Button),
            ControlInfo::new("SecondBarrel", InputControlBindingKind::Button),
            ControlInfo::new("Hover", InputControlBindingKind::Button),
        ],
    }
}

#[cfg(any(target_arch = "wasm32", target_os = "android", target_os = "ios", test))]
pub(super) fn gyroscope_device_description() -> InputDeviceDescription {
    InputDeviceDescription {
        id: GYROSCOPE_DEVICE_ID,
        layout: "Gyroscope".into(),
        name: "Gyroscope".to_string(),
        platform_user: None,
        controls: vec![ControlInfo::typed(
            "AngularVelocity",
            InputControlBindingKind::None,
            InputValueKind::Vector3,
        )],
    }
}

#[cfg(any(target_arch = "wasm32", target_os = "android", target_os = "ios", test))]
pub(super) fn accelerometer_device_description() -> InputDeviceDescription {
    InputDeviceDescription {
        id: ACCELEROMETER_DEVICE_ID,
        layout: "Accelerometer".into(),
        name: "Accelerometer".to_string(),
        platform_user: None,
        controls: vec![ControlInfo::typed(
            "Acceleration",
            InputControlBindingKind::None,
            InputValueKind::Vector3,
        )],
    }
}

#[cfg(any(target_arch = "wasm32", target_os = "android", target_os = "ios", test))]
pub(super) fn attitude_sensor_device_description() -> InputDeviceDescription {
    InputDeviceDescription {
        id: ATTITUDE_SENSOR_DEVICE_ID,
        layout: "AttitudeSensor".into(),
        name: "AttitudeSensor".to_string(),
        platform_user: None,
        controls: vec![ControlInfo::typed(
            "Attitude",
            InputControlBindingKind::None,
            InputValueKind::Quaternion,
        )],
    }
}

/// One decoded pen reading in engine units.
#[cfg(any(
    target_arch = "wasm32",
    target_os = "windows",
    target_os = "android",
    target_os = "ios",
    test
))]
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct PenSample {
    pub(super) position: [f32; 2],
    pub(super) pressure: f32,
    pub(super) tilt: [f32; 2],
    pub(super) twist: f32,
    pub(super) tip: bool,
    pub(super) eraser: bool,
    pub(super) first_barrel: bool,
    pub(super) second_barrel: bool,
    pub(super) hover: bool,
}

#[cfg(any(
    target_arch = "wasm32",
    target_os = "windows",
    target_os = "android",
    target_os = "ios",
    test
))]
impl PenSample {
    /// Emits all pen controls for `self` onto `emit` using `PEN_DEVICE_ID`.
    pub(super) fn emit(self, mut emit: impl FnMut(QueuedInputEvent)) {
        let mut push = |control_path: &'static str, value: InputValue| {
            emit(QueuedInputEvent {
                device_id: PEN_DEVICE_ID,
                control_path: control_path.into(),
                value,
            });
        };
        push("Pen/Position", InputValue::Vector2(self.position));
        push("Pen/Pressure", InputValue::Axis(self.pressure));
        push("Pen/Tilt", InputValue::Vector2(self.tilt));
        push("Pen/Twist", InputValue::Axis(self.twist));
        push("Pen/Tip", InputValue::Bool(self.tip));
        push("Pen/Eraser", InputValue::Bool(self.eraser));
        push("Pen/FirstBarrel", InputValue::Bool(self.first_barrel));
        push("Pen/SecondBarrel", InputValue::Bool(self.second_barrel));
        push("Pen/Hover", InputValue::Bool(self.hover));
    }

    /// A pen sample representing leaving range or cancellation: all buttons,
    /// hover, and pressure reset to rest.
    pub(super) fn released(position: [f32; 2]) -> Self {
        Self {
            position: sanitize_vec2(position),
            pressure: 0.0,
            tilt: [0.0, 0.0],
            twist: 0.0,
            tip: false,
            eraser: false,
            first_barrel: false,
            second_barrel: false,
            hover: false,
        }
    }
}

/// Phase of a web `PointerEvent` for a pen.
#[cfg(any(target_arch = "wasm32", test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum WebPenPhase {
    Move,
    Down,
    Up,
    Cancel,
    Leave,
}

/// Decodes a W3C `PointerEvent` with `pointerType == "pen"`.
#[cfg(any(target_arch = "wasm32", test))]
#[allow(clippy::too_many_arguments)]
pub(super) fn pen_sample_from_web_pointer(
    position: [f32; 2],
    pressure: f32,
    tilt_x_deg: i32,
    tilt_y_deg: i32,
    twist_deg: i32,
    button: i16,
    buttons: u16,
    phase: WebPenPhase,
) -> PenSample {
    if matches!(phase, WebPenPhase::Cancel | WebPenPhase::Leave) {
        return PenSample::released(position);
    }
    let mut tip = (buttons & 1) != 0;
    let mut first_barrel = (buttons & 2) != 0;
    let second_barrel = (buttons & 4) != 0;
    let mut eraser = (buttons & 32) != 0;
    if phase == WebPenPhase::Down && buttons == 0 {
        match button {
            0 => tip = true,
            2 => first_barrel = true,
            5 => eraser = true,
            _ => {}
        }
    }
    let touching = tip || eraser;
    PenSample {
        position: sanitize_vec2(position),
        pressure: if touching { normalize_pressure(pressure) } else { 0.0 },
        tilt: [
            normalize_tilt_degrees(tilt_x_deg as f32),
            normalize_tilt_degrees(tilt_y_deg as f32),
        ],
        twist: normalize_twist_degrees(twist_deg as f32),
        tip,
        eraser,
        first_barrel,
        second_barrel,
        hover: !touching,
    }
}

/// Decodes a Windows `POINTER_PEN_INFO` report.
#[cfg(any(target_os = "windows", test))]
#[allow(clippy::too_many_arguments)]
pub(super) fn pen_sample_from_windows_pen(
    position: [f32; 2],
    pressure: u32,
    tilt_x_deg: i32,
    tilt_y_deg: i32,
    rotation_deg: u32,
    pen_flags: u32,
    pointer_flags: u32,
    leaving: bool,
) -> PenSample {
    const PEN_FLAG_BARREL: u32 = 0x0000_0001;
    const PEN_FLAG_INVERTED: u32 = 0x0000_0002;
    const PEN_FLAG_ERASER: u32 = 0x0000_0004;
    const POINTER_FLAG_INRANGE: u32 = 0x0000_0002;
    const POINTER_FLAG_INCONTACT: u32 = 0x0000_0004;
    const POINTER_FLAG_CANCELED: u32 = 0x0000_8000;

    if leaving || (pointer_flags & POINTER_FLAG_CANCELED) != 0 {
        return PenSample::released(position);
    }
    let in_contact = (pointer_flags & POINTER_FLAG_INCONTACT) != 0;
    let in_range = (pointer_flags & POINTER_FLAG_INRANGE) != 0;
    let is_eraser_end = (pen_flags & (PEN_FLAG_ERASER | PEN_FLAG_INVERTED)) != 0;
    PenSample {
        position: sanitize_vec2(position),
        pressure: if in_contact {
            (pressure as f32 / 1024.0).clamp(0.0, 1.0)
        } else {
            0.0
        },
        tilt: [
            normalize_tilt_degrees(tilt_x_deg as f32),
            normalize_tilt_degrees(tilt_y_deg as f32),
        ],
        twist: normalize_twist_degrees(rotation_deg as f32),
        tip: in_contact && !is_eraser_end,
        eraser: in_contact && is_eraser_end,
        first_barrel: (pen_flags & PEN_FLAG_BARREL) != 0,
        second_barrel: false,
        hover: in_range && !in_contact,
    }
}

/// Decodes an Android `MotionEvent` stylus or eraser sample.
#[cfg(any(target_os = "android", test))]
#[allow(clippy::too_many_arguments)]
pub(super) fn pen_sample_from_android_motion(
    position: [f32; 2],
    pressure: f32,
    tilt_rad: f32,
    orientation_rad: f32,
    is_eraser: bool,
    button_state: i32,
    in_contact: bool,
    in_range: bool,
) -> PenSample {
    const BUTTON_STYLUS_PRIMARY: i32 = 32;
    const BUTTON_STYLUS_SECONDARY: i32 = 64;

    if !in_range && !in_contact {
        return PenSample::released(position);
    }
    PenSample {
        position: sanitize_vec2(position),
        pressure: if in_contact { normalize_pressure(pressure) } else { 0.0 },
        tilt: tilt_from_spherical(tilt_rad, orientation_rad),
        twist: 0.0,
        tip: in_contact && !is_eraser,
        eraser: in_contact && is_eraser,
        first_barrel: (button_state & BUTTON_STYLUS_PRIMARY) != 0,
        second_barrel: (button_state & BUTTON_STYLUS_SECONDARY) != 0,
        hover: in_range && !in_contact,
    }
}

/// Decodes an iOS `UITouch` (`UITouchTypePencil`) sample.
#[cfg(any(target_os = "ios", test))]
pub(super) fn pen_sample_from_ios_pencil(
    position: [f32; 2],
    force: f32,
    max_force: f32,
    altitude_rad: f32,
    azimuth_rad: f32,
    in_contact: bool,
    hovering: bool,
) -> PenSample {
    if !in_contact && !hovering {
        return PenSample::released(position);
    }
    let pressure = if !in_contact {
        0.0
    } else if max_force.is_finite() && max_force > 0.0 {
        normalize_pressure(force / max_force)
    } else {
        1.0
    };
    PenSample {
        position: sanitize_vec2(position),
        pressure,
        tilt: tilt_from_altitude_azimuth(altitude_rad, azimuth_rad),
        twist: 0.0,
        tip: in_contact,
        eraser: false,
        first_barrel: false,
        second_barrel: false,
        hover: hovering && !in_contact,
    }
}

/// Converts Android `AXIS_TILT` (0 perpendicular to `pi/2` flat) and
/// `AXIS_ORIENTATION` (0 up, `+pi/2` right, `pi` down) to normalized tilt
/// in `[-1, 1]`.
#[cfg(any(target_os = "android", test))]
pub(super) fn tilt_from_spherical(tilt_rad: f32, orientation_rad: f32) -> [f32; 2] {
    let tilt = f64::from(sanitize_finite(tilt_rad).clamp(0.0, FRAC_PI_2));
    let orientation = f64::from(sanitize_finite(orientation_rad));
    let (sin_t, cos_t) = tilt.sin_cos();
    let (sin_o, cos_o) = orientation.sin_cos();
    normalized_plane_tilt(sin_t * sin_o, -sin_t * cos_o, cos_t)
}

/// Converts iOS `altitudeAngle` (`pi/2` perpendicular to 0 flat) and
/// `azimuthAngleInView:` (0 right, `+pi/2` down) to normalized tilt in `[-1, 1]`.
#[cfg(any(target_os = "ios", test))]
pub(super) fn tilt_from_altitude_azimuth(altitude_rad: f32, azimuth_rad: f32) -> [f32; 2] {
    let altitude = f64::from(sanitize_finite(altitude_rad).clamp(0.0, FRAC_PI_2));
    let azimuth = f64::from(sanitize_finite(azimuth_rad));
    let (sin_a, cos_a) = altitude.sin_cos();
    let (sin_az, cos_az) = azimuth.sin_cos();
    normalized_plane_tilt(cos_a * cos_az, cos_a * sin_az, sin_a)
}

#[cfg(any(target_os = "android", target_os = "ios", test))]
fn normalized_plane_tilt(x: f64, y: f64, z: f64) -> [f32; 2] {
    let z = z.max(0.0);
    let axis = |component: f64| {
        let component = if component.abs() < 1e-6 { 0.0 } else { component };
        ((component.atan2(z) / std::f64::consts::FRAC_PI_2) as f32).clamp(-1.0, 1.0)
    };
    [axis(x), axis(y)]
}

/// Converts W3C `DeviceMotionEventRotationRate` (degrees/sec around Z/X/Y as
/// alpha/beta/gamma) into `[x, y, z]` angular velocity in radians/sec.
#[cfg(any(target_arch = "wasm32", test))]
pub(super) fn web_gyroscope_rad_per_sec(alpha_deg_s: f64, beta_deg_s: f64, gamma_deg_s: f64) -> [f32; 3] {
    [
        sanitize_finite(beta_deg_s.to_radians() as f32),
        sanitize_finite(gamma_deg_s.to_radians() as f32),
        sanitize_finite(alpha_deg_s.to_radians() as f32),
    ]
}

/// Converts W3C `DeviceOrientationEvent` intrinsic Z-X'-Y'' Euler angles
/// (`alpha`, `beta`, `gamma` in degrees) into a unit `[x, y, z, w]` quaternion.
#[cfg(any(target_arch = "wasm32", test))]
pub(super) fn web_attitude_quaternion(alpha_deg: f64, beta_deg: f64, gamma_deg: f64) -> [f32; 4] {
    let a = if alpha_deg.is_finite() {
        alpha_deg.to_radians() * 0.5
    } else {
        0.0
    };
    let b = if beta_deg.is_finite() {
        beta_deg.to_radians() * 0.5
    } else {
        0.0
    };
    let g = if gamma_deg.is_finite() {
        gamma_deg.to_radians() * 0.5
    } else {
        0.0
    };
    let (sa, ca) = a.sin_cos();
    let (sb, cb) = b.sin_cos();
    let (sg, cg) = g.sin_cos();
    normalize_quaternion([
        (ca * sb * cg - sa * cb * sg) as f32,
        (sa * sb * cg + ca * cb * sg) as f32,
        (sa * cb * cg + ca * sb * sg) as f32,
        (ca * cb * cg - sa * sb * sg) as f32,
    ])
}

/// Converts an Android `ASENSOR_TYPE_ROTATION_VECTOR` reading into a unit
/// `[x, y, z, w]` quaternion, reconstructing `w` when omitted or zero.
#[cfg(any(target_os = "android", test))]
pub(super) fn android_rotation_vector_quaternion(x: f32, y: f32, z: f32, w: Option<f32>) -> [f32; 4] {
    let x = sanitize_finite(x);
    let y = sanitize_finite(y);
    let z = sanitize_finite(z);
    let w = match w.filter(|value| value.is_finite() && *value != 0.0) {
        Some(value) => value,
        None => (1.0 - (x * x + y * y + z * z)).max(0.0).sqrt(),
    };
    normalize_quaternion([x, y, z, w])
}

/// Converts CoreMotion `userAcceleration` and `gravity` (in g-force) into
/// total acceleration in m/s^2.
#[cfg(any(target_os = "ios", test))]
pub(super) fn ios_acceleration_mps2(user_g: [f64; 3], gravity_g: [f64; 3]) -> [f32; 3] {
    let axis = |user: f64, gravity: f64| {
        let sum = (if user.is_finite() { user } else { 0.0 }) + (if gravity.is_finite() { gravity } else { 0.0 });
        sanitize_finite((sum * STANDARD_GRAVITY_MPS2) as f32)
    };
    [
        axis(user_g[0], gravity_g[0]),
        axis(user_g[1], gravity_g[1]),
        axis(user_g[2], gravity_g[2]),
    ]
}

/// Normalizes a quaternion to unit length, falling back to identity when the
/// input is zero or non-finite.
#[cfg(any(target_arch = "wasm32", target_os = "android", target_os = "ios", test))]
pub(super) fn normalize_quaternion(q: [f32; 4]) -> [f32; 4] {
    let x = sanitize_finite(q[0]);
    let y = sanitize_finite(q[1]);
    let z = sanitize_finite(q[2]);
    let w = sanitize_finite(q[3]);
    let len_sq = x * x + y * y + z * z + w * w;
    if len_sq < 1e-12 {
        return [0.0, 0.0, 0.0, 1.0];
    }
    let inv = len_sq.sqrt().recip();
    [x * inv, y * inv, z * inv, w * inv]
}

#[cfg(any(
    target_arch = "wasm32",
    target_os = "windows",
    target_os = "android",
    target_os = "ios",
    test
))]
pub(super) fn sanitize_finite(value: f32) -> f32 {
    if value.is_finite() { value } else { 0.0 }
}

#[cfg(any(
    target_arch = "wasm32",
    target_os = "windows",
    target_os = "android",
    target_os = "ios",
    test
))]
pub(super) fn sanitize_vec2(value: [f32; 2]) -> [f32; 2] {
    [sanitize_finite(value[0]), sanitize_finite(value[1])]
}

#[cfg(any(target_arch = "wasm32", target_os = "android", target_os = "ios", test))]
pub(super) fn sanitize_vec3(value: [f32; 3]) -> [f32; 3] {
    [
        sanitize_finite(value[0]),
        sanitize_finite(value[1]),
        sanitize_finite(value[2]),
    ]
}

#[cfg(any(
    target_arch = "wasm32",
    target_os = "windows",
    target_os = "android",
    target_os = "ios",
    test
))]
fn normalize_pressure(pressure: f32) -> f32 {
    sanitize_finite(pressure).clamp(0.0, 1.0)
}

#[cfg(any(target_arch = "wasm32", target_os = "windows", test))]
fn normalize_tilt_degrees(degrees: f32) -> f32 {
    (sanitize_finite(degrees) / 90.0).clamp(-1.0, 1.0)
}

#[cfg(any(target_arch = "wasm32", target_os = "windows", test))]
fn normalize_twist_degrees(degrees: f32) -> f32 {
    let wrapped = sanitize_finite(degrees).rem_euclid(360.0);
    let turns = wrapped / 360.0;
    if turns >= 1.0 { 0.0 } else { turns }
}

/// Side effect requested by [`WebSensorStateMachine`].
#[cfg(any(target_arch = "wasm32", test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum WebSensorAction {
    None,
    /// Ask the browser's `requestPermission()` now.
    PromptPermission,
    /// Attach `devicemotion` and `deviceorientation` listeners and register
    /// sensor devices.
    AttachListeners,
    /// Detach all motion listeners and unregister sensor devices.
    DetachListeners,
}

/// Pure permission and listener lifecycle state machine for web motion sensors.
#[cfg(any(target_arch = "wasm32", test))]
#[derive(Debug, Clone, Copy)]
pub(super) struct WebSensorStateMachine {
    enabled: bool,
    permission: MotionSensorPermission,
    needs_prompt: bool,
    listeners_attached: bool,
    awaiting_gesture: bool,
}

#[cfg(any(target_arch = "wasm32", test))]
impl WebSensorStateMachine {
    pub(super) fn new(needs_prompt: bool) -> Self {
        Self {
            enabled: false,
            permission: MotionSensorPermission::Undetermined,
            needs_prompt,
            listeners_attached: false,
            awaiting_gesture: false,
        }
    }

    pub(super) fn permission(&self) -> MotionSensorPermission {
        self.permission
    }

    pub(super) fn listeners_attached(&self) -> bool {
        self.listeners_attached
    }

    /// Game requested enabling motion sensors. Never fails; when a prompt is
    /// required outside a user gesture, stays `Pending` and waits for the next
    /// gesture.
    pub(super) fn request_enable(&mut self, in_user_gesture: bool) -> WebSensorAction {
        self.enabled = true;
        if self.permission == MotionSensorPermission::Denied {
            return WebSensorAction::None;
        }
        if !self.needs_prompt || self.permission == MotionSensorPermission::Granted {
            self.permission = MotionSensorPermission::Granted;
            self.awaiting_gesture = false;
            if !self.listeners_attached {
                self.listeners_attached = true;
                return WebSensorAction::AttachListeners;
            }
            return WebSensorAction::None;
        }
        self.permission = MotionSensorPermission::Pending;
        if in_user_gesture {
            self.awaiting_gesture = false;
            WebSensorAction::PromptPermission
        } else {
            self.awaiting_gesture = true;
            WebSensorAction::None
        }
    }

    /// A user gesture arrived on the canvas; retries a deferred prompt once.
    pub(super) fn on_user_gesture(&mut self) -> WebSensorAction {
        if self.enabled && self.awaiting_gesture && self.permission == MotionSensorPermission::Pending {
            self.awaiting_gesture = false;
            WebSensorAction::PromptPermission
        } else {
            WebSensorAction::None
        }
    }

    /// Browser refused to prompt because the call was outside a user gesture.
    pub(super) fn on_prompt_requires_gesture(&mut self) {
        if self.enabled && self.permission == MotionSensorPermission::Pending {
            self.awaiting_gesture = true;
        }
    }

    /// Browser resolved `requestPermission()` with `granted`.
    pub(super) fn on_prompt_result(&mut self, granted: bool) -> WebSensorAction {
        self.awaiting_gesture = false;
        if !granted {
            self.permission = MotionSensorPermission::Denied;
            if self.listeners_attached {
                self.listeners_attached = false;
                return WebSensorAction::DetachListeners;
            }
            return WebSensorAction::None;
        }
        self.permission = MotionSensorPermission::Granted;
        if self.enabled && !self.listeners_attached {
            self.listeners_attached = true;
            return WebSensorAction::AttachListeners;
        }
        WebSensorAction::None
    }

    /// Game requested disabling motion sensors. Always detaches any active
    /// listeners and cancels pending gesture retries.
    pub(super) fn request_disable(&mut self) -> WebSensorAction {
        self.enabled = false;
        self.awaiting_gesture = false;
        if self.permission == MotionSensorPermission::Pending {
            self.permission = MotionSensorPermission::Undetermined;
        }
        if self.listeners_attached {
            self.listeners_attached = false;
            return WebSensorAction::DetachListeners;
        }
        WebSensorAction::None
    }
}

#[cfg(test)]
#[path = "../tests/event_loop/pen_and_sensors.rs"]
mod tests;
