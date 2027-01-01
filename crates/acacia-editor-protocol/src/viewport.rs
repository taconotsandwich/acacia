use serde::{Deserialize, Serialize};
use serde_json::Value;

#[path = "viewport_handles.rs"]
mod handles;

pub use handles::{
    ToolDrawOutput, ToolHandle, ToolHandleEvent, ToolHandleKind, ToolHandlePhase, ToolHandleValue,
    validate_tool_handles,
};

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

/// How the 3D world hides a tool's shape. The 2D view draws every shape on top.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GizmoDepthMode {
    /// Hidden behind the world.
    DepthTested,
    /// Behind the world its alpha is multiplied by this, from 0 to 1.
    Occluded(f32),
    /// Drawn over the frame.
    Overlay,
}

/// Screen-space marker glyph shape carried by [`GizmoShape::Marker`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GizmoMarkerShape {
    #[default]
    Dot,
    Ring,
    Diamond,
    Cross,
    Square,
    SquareOutline,
}

impl GizmoMarkerShape {
    /// Every marker shape variant in declaration order.
    pub const ALL: [Self; 6] = [
        Self::Dot,
        Self::Ring,
        Self::Diamond,
        Self::Cross,
        Self::Square,
        Self::SquareOutline,
    ];
}

/// Why a [`ToolShape`], [`ToolHandle`] or [`GizmoShape`] was rejected by host validation.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ShapeValidationError {
    #[error("{shape} {field} must be finite")]
    NonFinite { shape: &'static str, field: &'static str },
    #[error("{shape} {field} must not be zero")]
    ZeroVector { shape: &'static str, field: &'static str },
    #[error("{shape} {field} must be finite and non-negative")]
    NegativeValue { shape: &'static str, field: &'static str },
    #[error("{shape} mesh must name a valid non-nil mesh asset")]
    InvalidMeshAsset { shape: &'static str },
    #[error("{shape} min must not exceed max")]
    InvalidBounds { shape: &'static str },
    #[error("an occluded shape needs an alpha from 0 to 1")]
    InvalidOccludedAlpha,
    #[error("duplicate tool handle id {id} in one draw")]
    DuplicateHandleId { id: u64 },
}

impl GizmoDepthMode {
    /// Rejects an occluded alpha outside 0 to 1.
    pub fn validate(self) -> Result<(), ShapeValidationError> {
        match self {
            Self::Occluded(alpha) if !(0.0..=1.0).contains(&alpha) => Err(ShapeValidationError::InvalidOccludedAlpha),
            _ => Ok(()),
        }
    }
}

fn check_finite(shape: &'static str, field: &'static str, values: &[f32]) -> Result<(), ShapeValidationError> {
    if values.iter().all(|value| value.is_finite()) {
        Ok(())
    } else {
        Err(ShapeValidationError::NonFinite { shape, field })
    }
}

fn check_non_zero(shape: &'static str, field: &'static str, values: &[f32]) -> Result<(), ShapeValidationError> {
    check_finite(shape, field, values)?;
    if values.iter().any(|value| *value != 0.0) {
        Ok(())
    } else {
        Err(ShapeValidationError::ZeroVector { shape, field })
    }
}

fn check_non_negative(shape: &'static str, field: &'static str, value: f32) -> Result<(), ShapeValidationError> {
    if value.is_finite() && value >= 0.0 {
        Ok(())
    } else {
        Err(ShapeValidationError::NegativeValue { shape, field })
    }
}

/// A shape the active editor tool draws for one frame, in world space, with
/// straight RGBA colours in 0..1. Each shape says how the 3D world hides it;
/// meshes are depth-tested. Screen shapes keep their
/// size, `pixels` logical pixels across, at any distance.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum ToolShape {
    Line {
        from: [f32; 3],
        to: [f32; 3],
        color: [f32; 4],
        #[serde(rename = "depthMode")]
        depth_mode: GizmoDepthMode,
    },
    Triangle {
        a: [f32; 3],
        b: [f32; 3],
        c: [f32; 3],
        color: [f32; 4],
        #[serde(rename = "depthMode")]
        depth_mode: GizmoDepthMode,
    },
    WireBox {
        center: [f32; 3],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rotation: Option<[f32; 4]>,
        size: [f32; 3],
        color: [f32; 4],
        #[serde(rename = "depthMode")]
        depth_mode: GizmoDepthMode,
    },
    WireSphere {
        center: [f32; 3],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rotation: Option<[f32; 4]>,
        radius: f32,
        color: [f32; 4],
        #[serde(rename = "depthMode")]
        depth_mode: GizmoDepthMode,
    },
    WireDisc {
        center: [f32; 3],
        normal: [f32; 3],
        radius: f32,
        color: [f32; 4],
        #[serde(rename = "depthMode")]
        depth_mode: GizmoDepthMode,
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
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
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
    /// A filled oriented box with `rotation` (x, y, z, w) and `size`.
    Box {
        center: [f32; 3],
        rotation: [f32; 4],
        size: [f32; 3],
        color: [f32; 4],
    },
    /// A filled sphere of `radius` around `center`.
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
    /// A screen-sized marker at `position`.
    Marker {
        position: [f32; 3],
        #[serde(rename = "sizePx")]
        size_px: f32,
        shape: GizmoMarkerShape,
        color: [f32; 4],
    },
    /// A world-anchored label at `position`, `size_px` logical pixels tall or
    /// at the editor's own label size.
    Label {
        position: [f32; 3],
        text: String,
        #[serde(rename = "sizePx", default, skip_serializing_if = "Option::is_none")]
        size_px: Option<f32>,
        color: [f32; 4],
    },
}

impl ToolShape {
    /// How the 3D world hides the shape; `None` for a mesh and for screen
    /// shapes, which always draw one way.
    pub fn depth_mode(&self) -> Option<GizmoDepthMode> {
        match *self {
            Self::Line { depth_mode, .. }
            | Self::Triangle { depth_mode, .. }
            | Self::WireBox { depth_mode, .. }
            | Self::WireSphere { depth_mode, .. }
            | Self::WireDisc { depth_mode, .. } => Some(depth_mode),
            Self::Mesh { .. } | Self::ScreenSquare { .. } | Self::ScreenDisc { .. } => None,
        }
    }

    /// Rejects non-finite coordinates, degenerate vectors, negative radii or
    /// pixel sizes, nil or malformed mesh asset identifiers and an occluded
    /// alpha outside 0 to 1. Box sizes may be negative as long as they are
    /// finite.
    pub fn validate(&self) -> Result<(), ShapeValidationError> {
        self.depth_mode().map_or(Ok(()), GizmoDepthMode::validate)?;
        match self {
            Self::Line { from, to, color, .. } => {
                check_finite("line", "from", from)?;
                check_finite("line", "to", to)?;
                check_finite("line", "color", color)
            }
            Self::Triangle { a, b, c, color, .. } => {
                check_finite("triangle", "a", a)?;
                check_finite("triangle", "b", b)?;
                check_finite("triangle", "c", c)?;
                check_finite("triangle", "color", color)
            }
            Self::WireBox {
                center,
                rotation,
                size,
                color,
                ..
            } => {
                check_finite("wireBox", "center", center)?;
                if let Some(rotation) = rotation {
                    check_non_zero("wireBox", "rotation", rotation)?;
                }
                check_finite("wireBox", "size", size)?;
                check_finite("wireBox", "color", color)
            }
            Self::WireSphere {
                center,
                rotation,
                radius,
                color,
                ..
            } => {
                check_finite("wireSphere", "center", center)?;
                if let Some(rotation) = rotation {
                    check_non_zero("wireSphere", "rotation", rotation)?;
                }
                check_non_negative("wireSphere", "radius", *radius)?;
                check_finite("wireSphere", "color", color)
            }
            Self::WireDisc {
                center,
                normal,
                radius,
                color,
                ..
            } => {
                check_finite("wireDisc", "center", center)?;
                check_non_zero("wireDisc", "normal", normal)?;
                check_non_negative("wireDisc", "radius", *radius)?;
                check_finite("wireDisc", "color", color)
            }
            Self::Mesh { mesh, world, tint } => {
                if !uuid::Uuid::parse_str(mesh).is_ok_and(|id| !id.is_nil()) {
                    return Err(ShapeValidationError::InvalidMeshAsset { shape: "mesh" });
                }
                check_finite("mesh", "world", world)?;
                check_finite("mesh", "tint", tint)
            }
            Self::ScreenSquare { at, pixels, color } => {
                check_finite("screenSquare", "at", at)?;
                check_non_negative("screenSquare", "pixels", *pixels)?;
                check_finite("screenSquare", "color", color)
            }
            Self::ScreenDisc { at, pixels, color } => {
                check_finite("screenDisc", "at", at)?;
                check_non_negative("screenDisc", "pixels", *pixels)?;
                check_finite("screenDisc", "color", color)
            }
        }
    }
}

impl GizmoShape {
    /// Rejects non-finite coordinates, degenerate vectors, and negative radii,
    /// heights, lengths, head sizes or pixel sizes. Box and rect sizes may be
    /// negative as long as they are finite.
    pub fn validate(&self) -> Result<(), ShapeValidationError> {
        match self {
            Self::Line { from, to, color } => {
                check_finite("line", "from", from)?;
                check_finite("line", "to", to)?;
                check_finite("line", "color", color)
            }
            Self::WireCube { center, size, color } => {
                check_finite("wireCube", "center", center)?;
                check_finite("wireCube", "size", size)?;
                check_finite("wireCube", "color", color)
            }
            Self::WireBox {
                center,
                rotation,
                size,
                color,
            } => {
                check_finite("wireBox", "center", center)?;
                check_non_zero("wireBox", "rotation", rotation)?;
                check_finite("wireBox", "size", size)?;
                check_finite("wireBox", "color", color)
            }
            Self::WireSphere { center, radius, color } => {
                check_finite("wireSphere", "center", center)?;
                check_non_negative("wireSphere", "radius", *radius)?;
                check_finite("wireSphere", "color", color)
            }
            Self::WireDisc {
                center,
                normal,
                radius,
                color,
            } => {
                check_finite("wireDisc", "center", center)?;
                check_non_zero("wireDisc", "normal", normal)?;
                check_non_negative("wireDisc", "radius", *radius)?;
                check_finite("wireDisc", "color", color)
            }
            Self::WireRect {
                center,
                rotation,
                size,
                color,
            } => {
                check_finite("wireRect", "center", center)?;
                check_non_zero("wireRect", "rotation", rotation)?;
                check_finite("wireRect", "size", size)?;
                check_finite("wireRect", "color", color)
            }
            Self::Point { position, color } => {
                check_finite("point", "position", position)?;
                check_finite("point", "color", color)
            }
            Self::Box {
                center,
                rotation,
                size,
                color,
            } => {
                check_finite("box", "center", center)?;
                check_non_zero("box", "rotation", rotation)?;
                check_finite("box", "size", size)?;
                check_finite("box", "color", color)
            }
            Self::Sphere { center, radius, color } => {
                check_finite("sphere", "center", center)?;
                check_non_negative("sphere", "radius", *radius)?;
                check_finite("sphere", "color", color)
            }
            Self::Arrow {
                from,
                to,
                head_size,
                color,
            } => {
                check_finite("arrow", "from", from)?;
                check_finite("arrow", "to", to)?;
                check_non_negative("arrow", "headSize", *head_size)?;
                check_finite("arrow", "color", color)
            }
            Self::Arc {
                center,
                normal,
                from_dir,
                radius,
                angle,
                color,
            } => {
                check_finite("arc", "center", center)?;
                check_non_zero("arc", "normal", normal)?;
                check_non_zero("arc", "fromDir", from_dir)?;
                check_non_negative("arc", "radius", *radius)?;
                check_finite("arc", "angle", &[*angle])?;
                check_finite("arc", "color", color)
            }
            Self::Capsule {
                center,
                rotation,
                radius,
                height,
                color,
            } => {
                check_finite("capsule", "center", center)?;
                check_non_zero("capsule", "rotation", rotation)?;
                check_non_negative("capsule", "radius", *radius)?;
                check_non_negative("capsule", "height", *height)?;
                check_finite("capsule", "color", color)
            }
            Self::Cylinder {
                center,
                rotation,
                radius,
                height,
                color,
            } => {
                check_finite("cylinder", "center", center)?;
                check_non_zero("cylinder", "rotation", rotation)?;
                check_non_negative("cylinder", "radius", *radius)?;
                check_non_negative("cylinder", "height", *height)?;
                check_finite("cylinder", "color", color)
            }
            Self::Cone {
                tip,
                direction,
                radius,
                height,
                color,
            } => {
                check_finite("cone", "tip", tip)?;
                check_non_zero("cone", "direction", direction)?;
                check_non_negative("cone", "radius", *radius)?;
                check_non_negative("cone", "height", *height)?;
                check_finite("cone", "color", color)
            }
            Self::Polyline { points, color, .. } => {
                for point in points {
                    check_finite("polyline", "points", point)?;
                }
                check_finite("polyline", "color", color)
            }
            Self::Cross { center, length, color } => {
                check_finite("cross", "center", center)?;
                check_non_negative("cross", "length", *length)?;
                check_finite("cross", "color", color)
            }
            Self::Axes {
                origin,
                rotation,
                length,
            } => {
                check_finite("axes", "origin", origin)?;
                check_non_zero("axes", "rotation", rotation)?;
                check_non_negative("axes", "length", *length)
            }
            Self::Marker {
                position,
                size_px,
                color,
                ..
            } => {
                check_finite("marker", "position", position)?;
                check_non_negative("marker", "sizePx", *size_px)?;
                check_finite("marker", "color", color)
            }
            Self::Label {
                position,
                size_px,
                color,
                ..
            } => {
                check_finite("label", "position", position)?;
                check_non_negative("label", "sizePx", size_px.unwrap_or_default())?;
                check_finite("label", "color", color)
            }
        }
    }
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
