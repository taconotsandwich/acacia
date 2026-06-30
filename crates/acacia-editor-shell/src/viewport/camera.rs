#[cfg(feature = "editor-package-acacia-render2d")]
use acacia_core::Entity;
#[cfg(feature = "editor-package-acacia-render2d")]
use acacia_ecs::GlobalTransform2D;
use acacia_ecs::GlobalTransform3D;
use acacia_render::camera::Projection;
use glam::{Quat, Vec3};

/// Editor world-view camera: an orbit rig with WASD freelook, driven by the
/// Unity navigation bindings. The eye position is *derived* from
/// `(pivot, yaw, pitch, distance)` every frame so it never accumulates drift,
/// and the view always looks at `pivot`.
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
const PITCH_LIMIT: f32 = 1.553_343;
const MIN_DISTANCE: f32 = 0.05;
const ORBIT_SENSITIVITY: f32 = 0.005;
pub(super) const ZOOM_SENSITIVITY: f32 = 0.0015;
const PAN_SENSITIVITY: f32 = 0.0015;
pub(super) const EDITOR_CAMERA_CLEAR_COLOR: [f32; 4] = [0.10, 0.11, 0.13, 1.0];
#[cfg(feature = "editor-package-acacia-render2d")]
pub(super) const EDITOR_CAMERA_2D_FALLBACK_ZOOM: f32 = 1.0;
const DEFAULT_EDITOR_CAMERA_YAW: f32 = -2.356_194_5;
const DEFAULT_EDITOR_CAMERA_PITCH: f32 = 0.615_479_7;
const DEFAULT_EDITOR_CAMERA_DISTANCE: f32 = 1.732_050_8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum WorldCameraMode {
    Editor,
    Runtime,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RenderSurface {
    Editor,
    Runtime,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewportViewMode {
    D3,
    D2,
}

impl ViewportViewMode {
    pub fn from_index(index: i32) -> Option<Self> {
        match index {
            0 => Some(Self::D3),
            1 => Some(Self::D2),
            _ => None,
        }
    }

    pub fn index(self) -> i32 {
        match self {
            Self::D3 => 0,
            Self::D2 => 1,
        }
    }
}

impl Default for EditorCamera {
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

#[cfg(feature = "editor-package-acacia-render2d")]
pub(super) fn spawn_editor_camera_2d(app: &mut acacia_app::App) -> Entity {
    let editor_camera_2d = app.world.spawn();
    app.world.add_component(
        editor_camera_2d,
        acacia_render2d::Camera2D {
            enabled: false,
            priority: 10_000,
            background_color: EDITOR_CAMERA_CLEAR_COLOR,
            ..Default::default()
        },
    );
    app.world
        .add_component(editor_camera_2d, GlobalTransform2D::identity());
    editor_camera_2d
}

impl EditorCamera {
    /// Orientation: yaw about world Y, then pitch about local X.
    fn rotation(&self) -> Quat {
        Quat::from_rotation_y(self.yaw) * Quat::from_rotation_x(self.pitch)
    }

    /// World-space eye position. `Camera3D` renders along local +Z, so the eye
    /// sits behind the pivot along -forward and looks back toward it.
    pub fn eye(&self) -> Vec3 {
        self.pivot - self.rotation() * (Vec3::Z * self.distance)
    }

    /// The point the camera looks at (orbit pivot). The gizmo math reconstructs
    /// the same view from `(eye, target)`, so this must stay the look-at target.
    pub fn target(&self) -> Vec3 {
        self.pivot
    }

    /// The camera entity's world transform. `Camera3D::view_matrix` reads forward
    /// as `rotation * +Z` and up as `rotation * Y`; with this transform that
    /// forward points exactly at `pivot`.
    pub fn global_transform(&self) -> GlobalTransform3D {
        GlobalTransform3D {
            position: self.eye(),
            rotation: self.rotation(),
            scale: Vec3::ONE,
        }
    }

    /// Alt+LMB orbit: yaw/pitch by a mouse delta in pixels.
    pub fn orbit(&mut self, dx: f32, dy: f32) {
        self.yaw -= dx * ORBIT_SENSITIVITY;
        self.pitch = (self.pitch - dy * ORBIT_SENSITIVITY).clamp(-PITCH_LIMIT, PITCH_LIMIT);
    }

    /// MMB pan: slide the pivot in the camera's screen plane. Scaled by distance
    /// so it feels the same at any zoom level.
    pub fn pan(&mut self, dx: f32, dy: f32) {
        let rot = self.rotation();
        let right = rot * Vec3::X;
        let up = rot * Vec3::Y;
        let scale = self.distance * PAN_SENSITIVITY;
        self.pivot += (-dx * right + dy * up) * scale;
    }

    /// Wheel zoom: exponential dolly toward/away from the pivot. Positive `delta`
    /// zooms in.
    pub fn zoom(&mut self, delta: f32) {
        let factor = (-delta * ZOOM_SENSITIVITY).exp();
        self.distance = (self.distance * factor).max(MIN_DISTANCE);
    }

    /// RMB-drag look: first-person turn. The eye stays put and the pivot moves,
    /// so a subsequent WASD fly travels along the new look direction.
    pub fn look(&mut self, dx: f32, dy: f32) {
        let eye = self.eye();
        self.yaw -= dx * ORBIT_SENSITIVITY;
        self.pitch = (self.pitch - dy * ORBIT_SENSITIVITY).clamp(-PITCH_LIMIT, PITCH_LIMIT);
        self.pivot = eye + self.rotation() * (Vec3::Z * self.distance);
    }

    /// WASD/QE freelook: translate eye and pivot together. `dir` is in camera
    /// space (x=right, y=up, z=back toward the eye); `dt` is seconds.
    pub fn fly(&mut self, dir: Vec3, dt: f32) {
        if dir == Vec3::ZERO {
            return;
        }
        let world = self.rotation() * dir.normalize();
        self.pivot += world * self.fly_speed * dt;
    }

    /// Frame a world-space sphere (center + radius), e.g. the world bounds.
    pub fn frame(&mut self, center: Vec3, radius: f32) {
        self.pivot = center;
        self.distance = (radius * 2.5).max(MIN_DISTANCE);
    }
}

pub(super) fn projection_status(projection: &Projection) -> String {
    match projection {
        Projection::Perspective {
            fov_y,
            aspect,
            near,
            far,
        } => format!(
            "Perspective fov {:.1} aspect {:.2} near {:.2} far {:.0}",
            fov_y.to_degrees(),
            aspect,
            near,
            far
        ),
        Projection::Orthographic {
            left,
            right,
            bottom,
            top,
            near,
            far,
        } => format!(
            "Orthographic {:.2}x{:.2} near {:.2} far {:.0}",
            right - left,
            top - bottom,
            near,
            far
        ),
    }
}
