use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Authoring snap preferences, shared by the managed and Rust editor APIs.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SnapSettings {
    pub enabled: bool,
    pub move_step: f32,
    pub rotate_degrees: f32,
    pub scale_step: f32,
}

impl Default for SnapSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            move_step: 1.0,
            rotate_degrees: 15.0,
            scale_step: 0.1,
        }
    }
}

/// Button associated with a tool event. Hover has no button; a captured
/// drag and its release keep the button that initiated the gesture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[repr(i32)]
#[serde(rename_all = "camelCase")]
pub enum ToolPointerButton {
    None = 0,
    Primary = 1,
    Secondary = 2,
    Middle = 3,
}

/// What a viewport tool did with an input event. A captured pointer goes to
/// the tool alone until it is released.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[repr(i32)]
#[serde(rename_all = "camelCase")]
pub enum ToolResponse {
    #[default]
    Ignored = 0,
    Handled = 1,
    Captured = 2,
}

impl ToolResponse {
    pub const fn from_code(code: i32) -> Option<Self> {
        match code {
            0 => Some(Self::Ignored),
            1 => Some(Self::Handled),
            2 => Some(Self::Captured),
            _ => None,
        }
    }
}

/// The pointer phase of the button offered to the active viewport tool. `Drag`
/// is a move while the tool holds pointer capture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[repr(i32)]
#[serde(rename_all = "camelCase")]
pub enum ToolPointerPhase {
    Down = 0,
    Move = 1,
    Drag = 2,
    Up = 3,
}

/// Modifier keys held during a viewport tool event.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ToolModifiers {
    pub shift: bool,
    pub control: bool,
    pub alt: bool,
    pub meta: bool,
}

impl ToolModifiers {
    /// Packs the held modifiers into the managed interop bitmask.
    pub const fn bits(self) -> i32 {
        (self.shift as i32) | ((self.control as i32) << 1) | ((self.alt as i32) << 2) | ((self.meta as i32) << 3)
    }
}

/// A pointer event in the world viewport: panel coordinates and the world ray under them.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolPointerEvent {
    pub phase: ToolPointerPhase,
    pub button: ToolPointerButton,
    pub modifiers: ToolModifiers,
    pub position: [f32; 2],
    pub ray_origin: [f32; 3],
    pub ray_direction: [f32; 3],
    pub view_projection: [f32; 16],
    pub view_size: [f32; 2],
}

/// The view the active editor tool draws for: the world view-projection,
/// column-major, and the panel's size in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolView {
    pub view_projection: [f32; 16],
    pub size: [f32; 2],
}

/// A shape the active editor tool draws for one frame, in world space, with
/// straight RGBA colours in 0..1. Overlay shapes draw over the frame; the others
/// and meshes are depth-tested against the 3D world. Screen shapes keep their
/// size, `pixels` logical pixels across, at any distance.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ToolShape {
    Line {
        from: [f32; 3],
        to: [f32; 3],
        color: [f32; 4],
        overlay: bool,
    },
    Triangle {
        a: [f32; 3],
        b: [f32; 3],
        c: [f32; 3],
        color: [f32; 4],
        overlay: bool,
    },
    WireBox {
        center: [f32; 3],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rotation: Option<[f32; 4]>,
        size: [f32; 3],
        color: [f32; 4],
        overlay: bool,
    },
    WireSphere {
        center: [f32; 3],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rotation: Option<[f32; 4]>,
        radius: f32,
        color: [f32; 4],
        overlay: bool,
    },
    WireDisc {
        center: [f32; 3],
        normal: [f32; 3],
        radius: f32,
        color: [f32; 4],
        overlay: bool,
    },
    /// An imported mesh's triangles, placed by the column-major `world`.
    Mesh {
        mesh: String,
        world: [f32; 16],
        tint: [f32; 4],
    },
    ScreenSquare {
        at: [f32; 3],
        pixels: f32,
        color: [f32; 4],
    },
    ScreenDisc {
        at: [f32; 3],
        pixels: f32,
        color: [f32; 4],
    },
}

/// The drawers of one script type and the nodes they draw for.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GizmoBatch {
    pub component: String,
    pub targets: Vec<GizmoBatchTarget>,
    pub runs: Vec<GizmoRun>,
}

/// One node carrying the batch's script: its world transform and the script's
/// authored fields.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GizmoBatchTarget {
    pub node: String,
    pub selected: bool,
    pub position: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
    pub fields: Value,
}

/// One drawer and the batch targets it runs for, by index.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GizmoRun {
    pub type_name: String,
    pub method: String,
    pub targets: Vec<usize>,
}

/// What a batch's drawers drew, and why any of them failed.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GizmoBatchResult {
    #[serde(default)]
    pub shapes: Vec<GizmoShape>,
    #[serde(default)]
    pub errors: Vec<String>,
}

/// A shape in world space; `color` is straight RGBA in 0..1 and `rotation` a
/// quaternion as x, y, z, w.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum GizmoShape {
    Line {
        from: [f32; 3],
        to: [f32; 3],
        color: [f32; 4],
    },
    /// An axis-aligned box.
    WireCube {
        center: [f32; 3],
        size: [f32; 3],
        color: [f32; 4],
    },
    /// A box turned by `rotation`.
    WireBox {
        center: [f32; 3],
        rotation: [f32; 4],
        size: [f32; 3],
        color: [f32; 4],
    },
    WireSphere {
        center: [f32; 3],
        radius: f32,
        color: [f32; 4],
    },
    /// A circle in the plane facing `normal`.
    WireDisc {
        center: [f32; 3],
        normal: [f32; 3],
        radius: f32,
        color: [f32; 4],
    },
    /// A rectangle in the local XY plane of `rotation`, facing its +Z.
    WireRect {
        center: [f32; 3],
        rotation: [f32; 4],
        size: [f32; 2],
        color: [f32; 4],
    },
    /// A marker of fixed screen size at `position`.
    Point { position: [f32; 3], color: [f32; 4] },
    /// A solid/oriented box with `rotation` (x, y, z, w) and `size`.
    Box {
        center: [f32; 3],
        rotation: [f32; 4],
        size: [f32; 3],
        color: [f32; 4],
    },
    /// A sphere outline of `radius` around `center`.
    Sphere {
        center: [f32; 3],
        radius: f32,
        color: [f32; 4],
    },
    /// A directional arrow from `from` to `to` with arrowhead size `head_size`.
    Arrow {
        from: [f32; 3],
        to: [f32; 3],
        #[serde(rename = "headSize")]
        head_size: f32,
        color: [f32; 4],
    },
    /// A circular arc centered at `center` sweeping `angle` radians from `from_dir` about `normal`.
    Arc {
        center: [f32; 3],
        normal: [f32; 3],
        #[serde(rename = "fromDir")]
        from_dir: [f32; 3],
        radius: f32,
        angle: f32,
        color: [f32; 4],
    },
    /// A capsule wireframe centered at `center`, turned by `rotation`.
    Capsule {
        center: [f32; 3],
        rotation: [f32; 4],
        radius: f32,
        height: f32,
        color: [f32; 4],
    },
    /// A cylinder wireframe centered at `center`, turned by `rotation`.
    Cylinder {
        center: [f32; 3],
        rotation: [f32; 4],
        radius: f32,
        height: f32,
        color: [f32; 4],
    },
    /// A cone wireframe from `tip` along `direction` of `height` and base `radius`.
    Cone {
        tip: [f32; 3],
        direction: [f32; 3],
        radius: f32,
        height: f32,
        color: [f32; 4],
    },
    /// A connected sequence of world-space vertices, optionally `closed`.
    Polyline {
        points: Vec<[f32; 3]>,
        closed: bool,
        color: [f32; 4],
    },
    /// A 3D crosshair at `center` with arm length `length`.
    Cross {
        center: [f32; 3],
        length: f32,
        color: [f32; 4],
    },
    /// A coordinate triad at `origin`, turned by `rotation`, with arm `length`.
    Axes {
        origin: [f32; 3],
        rotation: [f32; 4],
        length: f32,
    },
    /// A screen-sized marker at `position` with pixel size and shape name.
    Marker {
        position: [f32; 3],
        #[serde(rename = "sizePx")]
        size_px: f32,
        shape: String,
        color: [f32; 4],
    },
    /// A world-anchored label at `position`.
    Label {
        position: [f32; 3],
        text: String,
        color: [f32; 4],
    },
}

/// What an authoring gizmo of the scene view stands for. Each kind has its
/// own icon and its own gizmo group, so hiding the group hides the kind's
/// icons and shapes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GizmoKind {
    Light,
    Camera,
    Audio,
}

/// A component whose nodes the scene view marks with the screen-space icon
/// of `kind`; a click on the icon selects the node, so nodes without a mesh
/// can be picked. Package editors add these to the `EditorRegistry`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GizmoIconComponent {
    /// The component's descriptor key, such as `acacia.render3d.PointLight3D`.
    pub component: &'static str,
    pub kind: GizmoKind,
}

#[cfg(test)]
#[path = "tests/viewport.rs"]
mod tests;
