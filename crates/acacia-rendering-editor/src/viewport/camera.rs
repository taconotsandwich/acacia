macro_rules! world_view_visibility {
    ($test_visibility:vis) => {
use acacia_ecs::WorldTransform3D;
use acacia_editor_host::world_view::view3d::ViewPose;
use acacia_editor_theme::viewport::{CANVAS_BG, rgba_u8};
use glam::{Quat, Vec3};

/// Editor world-view camera: an orbit rig with WASD freelook, driven by the
/// Unity navigation bindings. The eye position is *derived* from
/// `(pivot, yaw, pitch, distance)` every frame so it never accumulates drift,
/// and the view always looks at `pivot`.
#[doc(hidden)]
pub struct EditorCamera {
    /// World-space point the camera orbits around / looks at.
    pivot: Vec3,
    /// Yaw around world +Y, radians.
    yaw: f32,
    /// Pitch around the camera's local +X, radians, clamped near +/-90 deg.
    pitch: f32,
    /// Orbit radius (eye-to-pivot distance).
    distance: f32,
    /// Freelook movement speed, world units per second.
    fly_speed: f32,
}

/// Just under 90 degrees, so the orbit never gimbal-flips over the pole.
#[doc(hidden)]
$test_visibility const PITCH_LIMIT: f32 = 1.553_343;
#[doc(hidden)]
$test_visibility const MIN_DISTANCE: f32 = 0.05;
#[doc(hidden)]
$test_visibility const ORBIT_SENSITIVITY: f32 = 0.005;
#[doc(hidden)]
$test_visibility const ZOOM_SENSITIVITY: f32 = 0.0015;
#[doc(hidden)]
$test_visibility const PAN_SENSITIVITY: f32 = 0.0015;
/// The viewport's canvas color, which the editor's 2D camera clears to.
#[doc(hidden)]
$test_visibility const EDITOR_CAMERA_CLEAR_COLOR: acacia_core::Color = {
    let [red, green, blue, alpha] = rgba_u8(CANVAS_BG);
    acacia_core::Color::new(
        red as f32 / 255.0,
        green as f32 / 255.0,
        blue as f32 / 255.0,
        alpha as f32 / 255.0,
    )
};
/// The sRGB color the editor's 3D camera clears to: the one whose linear
/// light is the canvas color's own numbers, which the vertex colors of the
/// grid fade into.
#[doc(hidden)]
$test_visibility fn editor_camera_3d_clear_color() -> acacia_core::Color {
    let canvas = EDITOR_CAMERA_CLEAR_COLOR;
    acacia_core::Color::from_linear(acacia_core::Vector4::new(canvas.r(), canvas.g(), canvas.b(), canvas.a()))
}
#[doc(hidden)]
$test_visibility const DEFAULT_EDITOR_CAMERA_YAW: f32 = -2.356_194_5;
#[doc(hidden)]
$test_visibility const DEFAULT_EDITOR_CAMERA_PITCH: f32 = 0.615_479_7;
#[doc(hidden)]
$test_visibility const DEFAULT_EDITOR_CAMERA_DISTANCE: f32 = 1.732_050_8;
#[doc(hidden)]
$test_visibility const EDITOR_CAMERA_FOV_Y: f32 = std::f32::consts::FRAC_PI_3;
#[doc(hidden)]
$test_visibility const EDITOR_CAMERA_NEAR: f32 = 0.1;
#[doc(hidden)]
$test_visibility const EDITOR_CAMERA_FAR: f32 = 1000.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[doc(hidden)]
$test_visibility enum WorldCameraMode {
    Editor,
    Runtime,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[doc(hidden)]
$test_visibility enum RenderSurface {
    Editor,
    Runtime,
}

impl Default for EditorCamera {
    #[doc(hidden)]
    fn default() -> Self {
        Self {
            pivot: Vec3::ZERO,
            yaw: DEFAULT_EDITOR_CAMERA_YAW,
            pitch: DEFAULT_EDITOR_CAMERA_PITCH,
            distance: DEFAULT_EDITOR_CAMERA_DISTANCE,
            fly_speed: 6.0,
        }
    }
}

impl EditorCamera {
    /// Orientation: yaw about world Y, then pitch about local X.
    #[doc(hidden)]
    $test_visibility fn rotation(&self) -> Quat {
        Quat::from_rotation_y(self.yaw) * Quat::from_rotation_x(self.pitch)
    }

    /// World-space eye position. `Camera3D` renders along local +Z, so the eye
    /// sits behind the pivot along -forward and looks back toward it.
    /// The yaw about Y and the pitch about X the camera looks along.
    #[doc(hidden)]
    $test_visibility fn angles(&self) -> (f32, f32) {
        (self.yaw, self.pitch)
    }

    /// Look along `yaw` and `pitch` at the same pivot and distance.
    #[doc(hidden)]
    $test_visibility fn set_angles(&mut self, yaw: f32, pitch: f32) {
        self.yaw = yaw;
        self.pitch = pitch;
    }

    #[doc(hidden)]
    pub fn eye(&self) -> Vec3 {
        self.pivot - self.rotation() * (Vec3::Z * self.distance)
    }

    /// The point the camera looks at (orbit pivot). The gizmo math reconstructs
    /// the same view from `(eye, target)`, so this must stay the look-at target.
    #[doc(hidden)]
    pub fn target(&self) -> Vec3 {
        self.pivot
    }

    /// The camera entity's world transform. `Camera3D::view_matrix` reads forward
    /// as `rotation * +Z` and up as `rotation * Y`; with this transform that
    /// forward points exactly at `pivot`.
    #[doc(hidden)]
    pub fn world_transform(&self) -> WorldTransform3D {
        acacia_ecs::engine::world_transform_3d(self.eye(), self.rotation(), Vec3::ONE)
    }

    /// Alt+LMB orbit: yaw/pitch by a mouse delta in pixels.
    #[doc(hidden)]
    pub fn orbit(&mut self, dx: f32, dy: f32) {
        self.yaw -= dx * ORBIT_SENSITIVITY;
        self.pitch = (self.pitch - dy * ORBIT_SENSITIVITY).clamp(-PITCH_LIMIT, PITCH_LIMIT);
    }

    /// MMB pan: slide the pivot in the camera's screen plane. Scaled by distance
    /// so it feels the same at any zoom level.
    #[doc(hidden)]
    pub fn pan(&mut self, dx: f32, dy: f32) {
        let rot = self.rotation();
        let right = rot * Vec3::X;
        let up = rot * Vec3::Y;
        let scale = self.distance * PAN_SENSITIVITY;
        self.pivot += (-dx * right + dy * up) * scale;
    }

    /// Wheel zoom: exponential dolly toward/away from the pivot. Positive `delta`
    /// zooms in.
    #[doc(hidden)]
    pub fn zoom(&mut self, delta: f32) {
        let factor = (-delta * ZOOM_SENSITIVITY).exp();
        self.distance = (self.distance * factor).max(MIN_DISTANCE);
    }

    /// RMB-drag look: first-person turn. The eye stays put and the pivot moves,
    /// so a subsequent WASD fly travels along the new look direction.
    #[doc(hidden)]
    pub fn look(&mut self, dx: f32, dy: f32) {
        let eye = self.eye();
        self.yaw -= dx * ORBIT_SENSITIVITY;
        self.pitch = (self.pitch - dy * ORBIT_SENSITIVITY).clamp(-PITCH_LIMIT, PITCH_LIMIT);
        self.pivot = eye + self.rotation() * (Vec3::Z * self.distance);
    }

    /// WASD/QE freelook: translate eye and pivot together. `dir` is in camera
    /// space (x=right, y=up, z=back toward the eye); `dt` is seconds.
    #[doc(hidden)]
    pub fn fly(&mut self, dir: Vec3, dt: f32) {
        if dir == Vec3::ZERO {
            return;
        }
        let world = self.rotation() * dir.normalize();
        self.pivot += world * self.fly_speed * dt;
    }

    /// Frame a world-space sphere (center + radius), e.g. the world bounds.
    #[doc(hidden)]
    pub fn frame(&mut self, center: Vec3, radius: f32) {
        self.pivot = center;
        self.distance = framing_distance(radius);
    }
}

/// How far from its centre the 3D view frames a sphere of `radius`.
#[doc(hidden)]
$test_visibility fn framing_distance(radius: f32) -> f32 {
    (radius * 2.5).max(MIN_DISTANCE)
}

/// The height of the z = 0 plane the 2D view shows to frame a sphere of
/// `radius`: what the 3D view shows at the sphere's centre when it frames it.
#[doc(hidden)]
$test_visibility fn framed_view_height(radius: f32) -> f32 {
    2.0 * framing_distance(radius) * (EDITOR_CAMERA_FOV_Y * 0.5).tan()
}

/// The editor camera's pose in the 3D view at `transform`.
#[doc(hidden)]
$test_visibility fn perspective_pose(transform: WorldTransform3D, aspect: f32) -> ViewPose {
    ViewPose::Perspective {
        transform,
        fov_y: EDITOR_CAMERA_FOV_Y,
        aspect,
        near: EDITOR_CAMERA_NEAR,
        far: EDITOR_CAMERA_FAR,
    }
}
    };
}

#[cfg(feature = "test-support")]
world_view_visibility!(pub);
#[cfg(not(feature = "test-support"))]
world_view_visibility!(pub(crate));
