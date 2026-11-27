macro_rules! world_view_visibility {
    ($test_visibility:vis) => {
#[cfg(feature = "rendering2d")]
use acacia_core::Entity;
#[cfg(feature = "rendering2d")]
use acacia_ecs::GlobalTransform2D;
use acacia_ecs::GlobalTransform3D;
use acacia_render3d::{Camera3D, Projection};
use glam::{Mat4, Quat, Vec3};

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
#[doc(hidden)]
$test_visibility const EDITOR_CAMERA_CLEAR_COLOR: [f32; 4] = [0.10, 0.11, 0.13, 1.0];
#[cfg(feature = "rendering2d")]
#[doc(hidden)]
$test_visibility const EDITOR_CAMERA_2D_FALLBACK_ZOOM: f32 = 1.0;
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
/// How far in front of and behind the z = 0 plane the 2D view draws the 3D
/// world.
#[cfg(feature = "rendering2d")]
#[doc(hidden)]
$test_visibility const EDITOR_2D_VIEW_DEPTH: f32 = 1000.0;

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

#[cfg(feature = "rendering2d")]
#[doc(hidden)]
$test_visibility fn spawn_editor_camera_2d(app: &mut acacia_app::App) -> Entity {
    let editor_camera_2d = app.world.spawn();
    app.world.add_component(
        editor_camera_2d,
        acacia_render2d::Camera2D {
            priority: 10_000,
            background_color: EDITOR_CAMERA_CLEAR_COLOR,
            ..Default::default()
        },
    );
    app.world
        .add_component(editor_camera_2d, GlobalTransform2D::identity());
    app.world
        .set_component_enabled::<acacia_render2d::Camera2D>(editor_camera_2d, false);
    editor_camera_2d
}

impl EditorCamera {
    /// Orientation: yaw about world Y, then pitch about local X.
    #[doc(hidden)]
    $test_visibility fn rotation(&self) -> Quat {
        Quat::from_rotation_y(self.yaw) * Quat::from_rotation_x(self.pitch)
    }

    /// World-space eye position. `Camera3D` renders along local +Z, so the eye
    /// sits behind the pivot along -forward and looks back toward it.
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
    pub fn global_transform(&self) -> GlobalTransform3D {
        GlobalTransform3D {
            position: self.eye(),
            rotation: self.rotation(),
            scale: Vec3::ONE,
        }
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

/// The view-projection of a camera at `transform` with `projection`, as
/// `Camera3D` draws it.
#[doc(hidden)]
$test_visibility fn view_projection(transform: &GlobalTransform3D, projection: Projection) -> Mat4 {
    let camera = Camera3D {
        projection,
        ..Camera3D::default()
    };
    camera.projection_matrix() * camera.view_matrix(transform)
}

/// The editor camera's projection in the 3D view.
#[doc(hidden)]
$test_visibility fn perspective_projection(aspect: f32) -> Projection {
    Projection::Perspective {
        fov_y: EDITOR_CAMERA_FOV_Y,
        aspect,
        near: EDITOR_CAMERA_NEAR,
        far: EDITOR_CAMERA_FAR,
    }
}

/// The pose and projection that draw the 3D world over `rect` of the z = 0
/// plane where the 2D view draws its layer: looking down -Z with +Y up, from
/// in front of everything within [`EDITOR_2D_VIEW_DEPTH`] of the plane.
#[cfg(feature = "rendering2d")]
#[doc(hidden)]
$test_visibility fn orthographic_view_of(
    rect: acacia_render2d::Rect2,
) -> (GlobalTransform3D, Projection) {
    let center = (rect.min + rect.max) * 0.5;
    let half = (rect.max - rect.min) * 0.5;
    let transform = GlobalTransform3D {
        position: center.extend(EDITOR_2D_VIEW_DEPTH),
        // Exactly half a turn about +Y, which turns the camera's forward, +Z,
        // to -Z.
        rotation: Quat::from_xyzw(0.0, 1.0, 0.0, 0.0),
        scale: Vec3::ONE,
    };
    let projection = Projection::Orthographic {
        left: -half.x,
        right: half.x,
        bottom: -half.y,
        top: half.y,
        near: 0.0,
        far: 2.0 * EDITOR_2D_VIEW_DEPTH,
    };
    (transform, projection)
}

#[doc(hidden)]

$test_visibility fn projection_status(projection: &Projection) -> String {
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
    };
}

#[cfg(feature = "test-support")]
world_view_visibility!(pub);
#[cfg(not(feature = "test-support"))]
world_view_visibility!(pub(crate));
