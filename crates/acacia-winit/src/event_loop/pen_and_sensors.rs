//! Pure pen and motion sensor device descriptors, decoding helpers, and
//! browser permission state machine.
//!
//! All conversion and state-machine logic lives here without platform-gated
//! dependencies so host unit tests exercise every platform's decoding rules.

use acacia_input_core::control_path::InputDeviceId;
use acacia_input_core::provider::{
    ACCELEROMETER_DEVICE_ID, ATTITUDE_SENSOR_DEVICE_ID, GYROSCOPE_DEVICE_ID, InputDeviceDescription, QueuedInputEvent,
};
use acacia_input_core::types::MotionSensorPermission;

/// Platform motion sensor controller owned by [`super::input::WinitInputQueue`].
pub(super) trait MotionSensorBackend: Send {
    fn set_enabled(&mut self, enabled: bool);
    #[cfg(any(test, target_os = "android", target_os = "ios"))]
    fn set_paused(&mut self, _paused: bool) {}
    fn permission(&self) -> MotionSensorPermission;
    fn poll(&mut self, events: &mut Vec<QueuedInputEvent>, devices: &mut Vec<InputDeviceDescription>);
}

/// Whether `id` is one of the built-in motion sensor devices.
pub(super) fn is_motion_sensor_device(id: InputDeviceId) -> bool {
    matches!(
        id,
        GYROSCOPE_DEVICE_ID | ACCELEROMETER_DEVICE_ID | ATTITUDE_SENSOR_DEVICE_ID
    )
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

/// Pure pen descriptors and platform pen sample decoding.
#[cfg(any(target_arch = "wasm32", target_os = "windows", target_os = "ios", test))]
pub(super) mod pen {
    #[cfg(any(target_os = "ios", test))]
    use std::f32::consts::FRAC_PI_2;

    use acacia_core::Vector2;
    use acacia_input_core::provider::{ControlInfo, InputDeviceDescription, PEN_DEVICE_ID, QueuedInputEvent};
    use acacia_input_core::types::{InputControlBindingKind, InputValue, InputValueKind};

    use super::sanitize_finite;

    pub(in super::super) fn pen_device_description() -> InputDeviceDescription {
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

    /// One decoded pen reading in engine units.
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub(in super::super) struct PenSample {
        pub(in super::super) position: [f32; 2],
        pub(in super::super) pressure: f32,
        pub(in super::super) tilt: [f32; 2],
        pub(in super::super) twist: f32,
        pub(in super::super) tip: bool,
        pub(in super::super) eraser: bool,
        pub(in super::super) first_barrel: bool,
        pub(in super::super) second_barrel: bool,
        pub(in super::super) hover: bool,
    }

    impl PenSample {
        /// Emits all pen controls on the first sample (`last` is `None`), and
        /// only controls whose values changed on subsequent samples.
        pub(in super::super) fn emit_changes(self, last: &mut Option<Self>, mut emit: impl FnMut(QueuedInputEvent)) {
            let prev = *last;
            *last = Some(self);
            let mut push = |control_path: &'static str, value: InputValue| {
                emit(QueuedInputEvent {
                    device_id: PEN_DEVICE_ID,
                    control_path: control_path.into(),
                    value,
                });
            };
            if prev.is_none_or(|p| p.position != self.position) {
                push("Pen/Position", InputValue::Vector2(Vector2::from_array(self.position)));
            }
            if prev.is_none_or(|p| p.pressure != self.pressure) {
                push("Pen/Pressure", InputValue::Axis(self.pressure));
            }
            if prev.is_none_or(|p| p.tilt != self.tilt) {
                push("Pen/Tilt", InputValue::Vector2(Vector2::from_array(self.tilt)));
            }
            if prev.is_none_or(|p| p.twist != self.twist) {
                push("Pen/Twist", InputValue::Axis(self.twist));
            }
            if prev.is_none_or(|p| p.tip != self.tip) {
                push("Pen/Tip", InputValue::Button(self.tip));
            }
            if prev.is_none_or(|p| p.eraser != self.eraser) {
                push("Pen/Eraser", InputValue::Button(self.eraser));
            }
            if prev.is_none_or(|p| p.first_barrel != self.first_barrel) {
                push("Pen/FirstBarrel", InputValue::Button(self.first_barrel));
            }
            if prev.is_none_or(|p| p.second_barrel != self.second_barrel) {
                push("Pen/SecondBarrel", InputValue::Button(self.second_barrel));
            }
            if prev.is_none_or(|p| p.hover != self.hover) {
                push("Pen/Hover", InputValue::Button(self.hover));
            }
        }

        /// A pen sample representing leaving range or cancellation: all buttons,
        /// hover, and pressure reset to rest.
        pub(in super::super) fn released(position: [f32; 2]) -> Self {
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

    fn sanitize_vec2(value: [f32; 2]) -> [f32; 2] {
        [sanitize_finite(value[0]), sanitize_finite(value[1])]
    }

    #[cfg(any(target_arch = "wasm32", target_os = "ios", test))]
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

    /// Phase of a web `PointerEvent` for a pen.
    #[cfg(any(target_arch = "wasm32", test))]
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(in super::super) enum WebPenPhase {
        Move,
        Down,
        Up,
        Cancel,
        Leave,
    }

    /// Decodes a W3C `PointerEvent` with `pointerType == "pen"`.
    #[cfg(any(target_arch = "wasm32", test))]
    #[allow(clippy::too_many_arguments)]
    pub(in super::super) fn pen_sample_from_web_pointer(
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
    pub(in super::super) fn pen_sample_from_windows_pen(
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

    /// Decodes an iOS `UITouch` (`UITouchTypePencil`) sample.
    #[cfg(any(target_os = "ios", test))]
    pub(in super::super) fn pen_sample_from_ios_pencil(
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

    /// Converts iOS `altitudeAngle` (`pi/2` perpendicular to 0 flat) and
    /// `azimuthAngleInView:` (0 right, `+pi/2` down) to normalized tilt in `[-1, 1]`.
    #[cfg(any(target_os = "ios", test))]
    pub(in super::super) fn tilt_from_altitude_azimuth(altitude_rad: f32, azimuth_rad: f32) -> [f32; 2] {
        let altitude = f64::from(sanitize_finite(altitude_rad).clamp(0.0, FRAC_PI_2));
        let azimuth = f64::from(sanitize_finite(azimuth_rad));
        let (sin_a, cos_a) = altitude.sin_cos();
        let (sin_az, cos_az) = azimuth.sin_cos();
        normalized_plane_tilt(cos_a * cos_az, cos_a * sin_az, sin_a)
    }

    #[cfg(any(target_os = "ios", test))]
    fn normalized_plane_tilt(x: f64, y: f64, z: f64) -> [f32; 2] {
        let z = z.max(0.0);
        let axis = |component: f64| {
            let component = if component.abs() < 1e-6 { 0.0 } else { component };
            ((component.atan2(z) / std::f64::consts::FRAC_PI_2) as f32).clamp(-1.0, 1.0)
        };
        [axis(x), axis(y)]
    }
}

/// Pure motion sensor descriptors and platform sensor decoding.
#[cfg(any(target_arch = "wasm32", target_os = "android", target_os = "ios", test))]
pub(super) mod sensors {
    #[cfg(any(target_os = "android", target_os = "ios", test))]
    use acacia_input_core::control_path::InputDeviceId;
    use acacia_input_core::provider::{
        ACCELEROMETER_DEVICE_ID, ATTITUDE_SENSOR_DEVICE_ID, ControlInfo, GYROSCOPE_DEVICE_ID, InputDeviceDescription,
    };
    use acacia_input_core::types::{InputControlBindingKind, InputValueKind};

    use super::sanitize_finite;

    /// Standard gravity in metres per second squared, for converting CoreMotion
    /// g-force readings to m/s^2.
    #[cfg(any(target_os = "ios", test))]
    const STANDARD_GRAVITY_MPS2: f64 = 9.80665;

    /// Registers `build()` into `devices` only if no entry with `id` exists yet.
    #[cfg(any(target_os = "android", target_os = "ios", test))]
    pub(in super::super) fn ensure_device_in(
        devices: &mut Vec<InputDeviceDescription>,
        id: InputDeviceId,
        build: impl FnOnce() -> InputDeviceDescription,
    ) {
        if !devices.iter().any(|existing| existing.id == id) {
            devices.push(build());
        }
    }

    pub(in super::super) fn gyroscope_device_description() -> InputDeviceDescription {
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

    pub(in super::super) fn accelerometer_device_description() -> InputDeviceDescription {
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

    pub(in super::super) fn attitude_sensor_device_description() -> InputDeviceDescription {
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

    pub(in super::super) fn sanitize_vec3(value: [f32; 3]) -> [f32; 3] {
        [
            sanitize_finite(value[0]),
            sanitize_finite(value[1]),
            sanitize_finite(value[2]),
        ]
    }

    /// Normalizes a quaternion to unit length, falling back to identity when the
    /// input is zero or non-finite.
    pub(in super::super) fn normalize_quaternion(q: [f32; 4]) -> [f32; 4] {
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

    /// Decodes an Android `ASENSOR_TYPE_ACCELEROMETER` reading in m/s^2.
    /// Android reports reaction to gravity (`+9.81` along the upward axis at
    /// rest), which is the engine's unified accelerometer convention.
    #[cfg(any(target_os = "android", test))]
    pub(in super::super) fn android_acceleration_mps2(raw: [f32; 3]) -> [f32; 3] {
        sanitize_vec3(raw)
    }

    /// Converts an Android `ASENSOR_TYPE_ROTATION_VECTOR` reading into a unit
    /// `[x, y, z, w]` quaternion, reconstructing `w` when omitted or zero.
    #[cfg(any(target_os = "android", test))]
    pub(in super::super) fn android_rotation_vector_quaternion(x: f32, y: f32, z: f32, w: Option<f32>) -> [f32; 4] {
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
    /// total acceleration in m/s^2 using the unified Android reaction-to-gravity
    /// convention (`+9.81` along the upward axis at rest). CoreMotion measures
    /// gravity along the downward axis (`-1 g` when lying face up), so the sum
    /// is negated before scaling by standard gravity.
    #[cfg(any(target_os = "ios", test))]
    pub(in super::super) fn ios_acceleration_mps2(user_g: [f64; 3], gravity_g: [f64; 3]) -> [f32; 3] {
        let axis = |user: f64, gravity: f64| {
            let sum = (if user.is_finite() { user } else { 0.0 }) + (if gravity.is_finite() { gravity } else { 0.0 });
            let scaled = sanitize_finite((-sum * STANDARD_GRAVITY_MPS2) as f32);
            if scaled == 0.0 { 0.0 } else { scaled }
        };
        [
            axis(user_g[0], gravity_g[0]),
            axis(user_g[1], gravity_g[1]),
            axis(user_g[2], gravity_g[2]),
        ]
    }

    /// Converts W3C `DeviceMotionEventRotationRate` (degrees/sec around Z/X/Y as
    /// alpha/beta/gamma) into `[x, y, z]` angular velocity in radians/sec.
    #[cfg(any(target_arch = "wasm32", test))]
    pub(in super::super) fn web_gyroscope_rad_per_sec(alpha_deg_s: f64, beta_deg_s: f64, gamma_deg_s: f64) -> [f32; 3] {
        [
            sanitize_finite(beta_deg_s.to_radians() as f32),
            sanitize_finite(gamma_deg_s.to_radians() as f32),
            sanitize_finite(alpha_deg_s.to_radians() as f32),
        ]
    }

    /// Decodes a W3C `DeviceMotionEventRotationRate` reading, returning `None`
    /// when any axis is missing (`null`) or non-finite so desktop browsers
    /// without a gyroscope never register a fake device or emit synthetic zeros.
    #[cfg(any(target_arch = "wasm32", test))]
    pub(in super::super) fn decode_web_gyroscope_sample(
        alpha: Option<f64>,
        beta: Option<f64>,
        gamma: Option<f64>,
    ) -> Option<[f32; 3]> {
        let (Some(a), Some(b), Some(g)) = (alpha, beta, gamma) else {
            return None;
        };
        if !(a.is_finite() && b.is_finite() && g.is_finite()) {
            return None;
        }
        Some(web_gyroscope_rad_per_sec(a, b, g))
    }

    /// Decodes a W3C `DeviceMotionEvent.accelerationIncludingGravity` reading
    /// (already in the reaction-to-gravity convention, `+9.81` along the upward
    /// axis at rest), returning `None` when any axis is missing or non-finite.
    #[cfg(any(target_arch = "wasm32", test))]
    pub(in super::super) fn decode_web_accelerometer_sample(
        x: Option<f64>,
        y: Option<f64>,
        z: Option<f64>,
    ) -> Option<[f32; 3]> {
        let (Some(x), Some(y), Some(z)) = (x, y, z) else {
            return None;
        };
        if !(x.is_finite() && y.is_finite() && z.is_finite()) {
            return None;
        }
        Some(sanitize_vec3([x as f32, y as f32, z as f32]))
    }

    /// Converts W3C `DeviceOrientationEvent` intrinsic Z-X'-Y'' Euler angles
    /// (`alpha`, `beta`, `gamma` in degrees) into a unit `[x, y, z, w]` quaternion.
    #[cfg(any(target_arch = "wasm32", test))]
    pub(in super::super) fn web_attitude_quaternion(alpha_deg: f64, beta_deg: f64, gamma_deg: f64) -> [f32; 4] {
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

    /// Decodes a W3C `DeviceOrientationEvent` reading, returning `None` when
    /// any angle is missing (`null`) or non-finite.
    #[cfg(any(target_arch = "wasm32", test))]
    pub(in super::super) fn decode_web_attitude_sample(
        alpha: Option<f64>,
        beta: Option<f64>,
        gamma: Option<f64>,
    ) -> Option<[f32; 4]> {
        let (Some(a), Some(b), Some(g)) = (alpha, beta, gamma) else {
            return None;
        };
        if !(a.is_finite() && b.is_finite() && g.is_finite()) {
            return None;
        }
        Some(web_attitude_quaternion(a, b, g))
    }
}

/// Pure permission and listener lifecycle state machine for web motion sensors.
#[cfg(any(target_arch = "wasm32", test))]
pub(super) mod web_state {
    use acacia_input_core::types::MotionSensorPermission;

    /// Maximum gesture-prompt rejections (e.g. `pointerdown` failing user
    /// activation before `pointerup` succeeds) before giving up as `Denied`.
    pub(in super::super) const MAX_GESTURE_PROMPT_RETRIES: u8 = 3;

    /// Side effect requested by [`WebSensorStateMachine`].
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(in super::super) enum WebSensorAction {
        None,
        /// Ask the browser's `requestPermission()` now.
        PromptPermission,
        /// Attach `devicemotion` and `deviceorientation` listeners.
        AttachListeners,
        /// Detach all motion listeners and unregister sensor devices.
        DetachListeners,
    }

    /// Outcome of a gesture-prompt rejection (error, not explicit denial).
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(in super::super) enum WebPromptRetry {
        RetryOnGesture,
        ExhaustedDenied,
    }

    #[derive(Debug, Clone, Copy)]
    pub(in super::super) struct WebSensorStateMachine {
        enabled: bool,
        permission: MotionSensorPermission,
        needs_prompt: bool,
        prompt_granted: bool,
        listeners_attached: bool,
        awaiting_gesture: bool,
        prompt_in_flight: bool,
        gesture_prompt_failures: u8,
        sensor_reading_seen: bool,
        null_motion_seen: bool,
        null_orientation_seen: bool,
    }

    impl WebSensorStateMachine {
        pub(in super::super) fn new(needs_prompt: bool) -> Self {
            Self {
                enabled: false,
                permission: MotionSensorPermission::Undetermined,
                needs_prompt,
                prompt_granted: false,
                listeners_attached: false,
                awaiting_gesture: false,
                prompt_in_flight: false,
                gesture_prompt_failures: 0,
                sensor_reading_seen: false,
                null_motion_seen: false,
                null_orientation_seen: false,
            }
        }

        pub(in super::super) fn permission(&self) -> MotionSensorPermission {
            self.permission
        }

        pub(in super::super) fn is_probing_sensors(&self) -> bool {
            self.enabled
                && self.listeners_attached
                && !self.sensor_reading_seen
                && self.permission == MotionSensorPermission::Pending
        }

        #[cfg(test)]
        pub(in super::super) fn listeners_attached(&self) -> bool {
            self.listeners_attached
        }

        /// Game requested enabling motion sensors. On browsers with
        /// `requestPermission()`, stays `Pending` and waits for the next user
        /// gesture until the prompt is granted. Once permission is granted (or
        /// immediately on browsers without `requestPermission()`), attaches
        /// listeners in `Pending` until a real reading proves sensors exist
        /// (`Granted`) or null events / probe timeout prove none exist
        /// (`Denied`).
        pub(in super::super) fn request_enable(&mut self) -> WebSensorAction {
            self.enabled = true;
            if self.permission == MotionSensorPermission::Denied {
                return WebSensorAction::None;
            }
            if !self.needs_prompt || self.prompt_granted {
                self.awaiting_gesture = false;
                self.permission = if self.sensor_reading_seen {
                    MotionSensorPermission::Granted
                } else {
                    MotionSensorPermission::Pending
                };
                if !self.listeners_attached {
                    self.listeners_attached = true;
                    return WebSensorAction::AttachListeners;
                }
                return WebSensorAction::None;
            }
            self.permission = MotionSensorPermission::Pending;
            if self.prompt_in_flight {
                self.awaiting_gesture = false;
                return WebSensorAction::None;
            }
            self.awaiting_gesture = true;
            WebSensorAction::None
        }

        /// A user gesture arrived on the canvas (`pointerdown`, `pointerup`,
        /// or `keydown`); attempts a deferred permission prompt once.
        pub(in super::super) fn on_user_gesture(&mut self) -> WebSensorAction {
            if self.enabled
                && self.awaiting_gesture
                && !self.prompt_in_flight
                && self.permission == MotionSensorPermission::Pending
            {
                self.awaiting_gesture = false;
                self.prompt_in_flight = true;
                WebSensorAction::PromptPermission
            } else {
                WebSensorAction::None
            }
        }

        /// Browser rejected `requestPermission()` (for example because
        /// `pointerdown` is not a touch activation on iOS Safari). Retries up
        /// to [`MAX_GESTURE_PROMPT_RETRIES`] times before transitioning to
        /// `Denied`.
        pub(in super::super) fn on_prompt_requires_gesture(&mut self) -> WebPromptRetry {
            self.prompt_in_flight = false;
            self.gesture_prompt_failures = self.gesture_prompt_failures.saturating_add(1);
            if self.gesture_prompt_failures >= MAX_GESTURE_PROMPT_RETRIES {
                self.awaiting_gesture = false;
                self.permission = MotionSensorPermission::Denied;
                return WebPromptRetry::ExhaustedDenied;
            }
            if self.enabled && self.permission == MotionSensorPermission::Pending {
                self.awaiting_gesture = true;
            }
            WebPromptRetry::RetryOnGesture
        }

        /// Browser resolved `requestPermission()` with `"granted"` or denied.
        pub(in super::super) fn on_prompt_result(&mut self, granted: bool) -> WebSensorAction {
            self.prompt_in_flight = false;
            self.awaiting_gesture = false;
            if !granted {
                self.permission = MotionSensorPermission::Denied;
                if self.listeners_attached {
                    self.listeners_attached = false;
                    return WebSensorAction::DetachListeners;
                }
                return WebSensorAction::None;
            }
            self.prompt_granted = true;
            self.gesture_prompt_failures = 0;
            self.permission = if self.sensor_reading_seen {
                MotionSensorPermission::Granted
            } else {
                MotionSensorPermission::Pending
            };
            if self.enabled && !self.listeners_attached {
                self.listeners_attached = true;
                return WebSensorAction::AttachListeners;
            }
            WebSensorAction::None
        }

        /// Records a non-null reading from a browser sensor event, promoting
        /// a sensor-presence probe from `Pending` to `Granted`.
        pub(in super::super) fn on_sensor_reading(&mut self) {
            self.sensor_reading_seen = true;
            if self.enabled && self.permission == MotionSensorPermission::Pending {
                self.permission = MotionSensorPermission::Granted;
            }
        }

        /// Records an all-null `devicemotion` sentinel event while probing.
        pub(in super::super) fn on_null_motion_event(&mut self) -> WebSensorAction {
            self.null_motion_seen = true;
            if self.is_probing_sensors() && self.null_motion_seen && self.null_orientation_seen {
                return self.on_no_sensors_detected();
            }
            WebSensorAction::None
        }

        /// Records an all-null `deviceorientation` sentinel event while probing.
        pub(in super::super) fn on_null_orientation_event(&mut self) -> WebSensorAction {
            self.null_orientation_seen = true;
            if self.is_probing_sensors() && self.null_motion_seen && self.null_orientation_seen {
                return self.on_no_sensors_detected();
            }
            WebSensorAction::None
        }

        /// Marks a non-prompt browser as having no motion sensors, switching
        /// to `Denied` and detaching probe listeners.
        pub(in super::super) fn on_no_sensors_detected(&mut self) -> WebSensorAction {
            if !self.is_probing_sensors() {
                return WebSensorAction::None;
            }
            self.permission = MotionSensorPermission::Denied;
            self.awaiting_gesture = false;
            if self.listeners_attached {
                self.listeners_attached = false;
                return WebSensorAction::DetachListeners;
            }
            WebSensorAction::None
        }

        /// Game requested disabling motion sensors. Always detaches any active
        /// listeners and cancels pending gesture retries.
        pub(in super::super) fn request_disable(&mut self) -> WebSensorAction {
            self.enabled = false;
            self.awaiting_gesture = false;
            self.null_motion_seen = false;
            self.null_orientation_seen = false;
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
}

#[cfg(test)]
#[path = "../tests/event_loop/pen_and_sensors.rs"]
mod tests;
