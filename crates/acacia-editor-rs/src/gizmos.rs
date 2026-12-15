use std::cell::{Cell, RefCell};
use std::fmt;

use acacia_editor_protocol::viewport::{GizmoBatch, GizmoBatchResult, GizmoShape};
use acacia_script_rs::{
    __private::{self, AuthoredFieldError, AuthoredScriptFields, Table, encode_table},
    editor::{EDITOR_GIZMO_CALLBACKS, EditorDeclarationKind, GizmoInput, GizmoType},
};
use serde_json::Value;

pub use acacia_script_rs::editor::GizmoTarget;

/// Why an [`EditorGizmos`] draw call was rejected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GizmoDrawError {
    NonFiniteValue,
    ZeroVector { field: &'static str },
    OutsideDrawCallback,
}

impl fmt::Display for GizmoDrawError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NonFiniteValue => f.write_str("Gizmo geometry and colors must be finite"),
            Self::ZeroVector { field } => write!(f, "A gizmo {field} must not be zero"),
            Self::OutsideDrawCallback => f.write_str("EditorGizmos draws only inside a #[draw_gizmo] method."),
        }
    }
}

impl std::error::Error for GizmoDrawError {}

thread_local! {
    static DRAWING: Cell<*const RefCell<Vec<GizmoShape>>> = const { Cell::new(std::ptr::null()) };
}

pub struct EditorGizmos;

impl EditorGizmos {
    pub fn draw_line(from: [f32; 3], to: [f32; 3], color: Option<[f32; 4]>) -> Result<(), GizmoDrawError> {
        finite(from)?;
        finite(to)?;
        add(GizmoShape::Line {
            from,
            to,
            color: color_or_default(color)?,
        })
    }
    pub fn draw_wire_cube(center: [f32; 3], size: [f32; 3], color: Option<[f32; 4]>) -> Result<(), GizmoDrawError> {
        finite(center)?;
        finite(size)?;
        add(GizmoShape::WireCube {
            center,
            size,
            color: color_or_default(color)?,
        })
    }
    pub fn draw_wire_sphere(center: [f32; 3], radius: f32, color: Option<[f32; 4]>) -> Result<(), GizmoDrawError> {
        finite(center)?;
        finite([radius])?;
        add(GizmoShape::WireSphere {
            center,
            radius,
            color: color_or_default(color)?,
        })
    }
    /// A `size` box around `center` turned by `rotation`, a quaternion as
    /// x, y, z, w.
    pub fn draw_wire_box(
        center: [f32; 3],
        rotation: [f32; 4],
        size: [f32; 3],
        color: Option<[f32; 4]>,
    ) -> Result<(), GizmoDrawError> {
        finite(center)?;
        non_zero(rotation, "rotation")?;
        finite(size)?;
        add(GizmoShape::WireBox {
            center,
            rotation,
            size,
            color: color_or_default(color)?,
        })
    }
    /// A circle of `radius` around `center` in the plane facing `normal`.
    pub fn draw_wire_disc(
        center: [f32; 3],
        normal: [f32; 3],
        radius: f32,
        color: Option<[f32; 4]>,
    ) -> Result<(), GizmoDrawError> {
        finite(center)?;
        non_zero(normal, "normal")?;
        finite([radius])?;
        add(GizmoShape::WireDisc {
            center,
            normal,
            radius,
            color: color_or_default(color)?,
        })
    }
    /// A `size` rectangle around `center` in the local XY plane of
    /// `rotation`, facing its +Z.
    pub fn draw_wire_rect(
        center: [f32; 3],
        rotation: [f32; 4],
        size: [f32; 2],
        color: Option<[f32; 4]>,
    ) -> Result<(), GizmoDrawError> {
        finite(center)?;
        non_zero(rotation, "rotation")?;
        finite(size)?;
        add(GizmoShape::WireRect {
            center,
            rotation,
            size,
            color: color_or_default(color)?,
        })
    }
    /// A marker of fixed screen size at `position`.
    pub fn draw_point(position: [f32; 3], color: Option<[f32; 4]>) -> Result<(), GizmoDrawError> {
        finite(position)?;
        add(GizmoShape::Point {
            position,
            color: color_or_default(color)?,
        })
    }
    /// An oriented box around `center` turned by `rotation` (x, y, z, w).
    pub fn draw_box(
        center: [f32; 3],
        rotation: [f32; 4],
        size: [f32; 3],
        color: Option<[f32; 4]>,
    ) -> Result<(), GizmoDrawError> {
        finite(center)?;
        non_zero(rotation, "rotation")?;
        finite(size)?;
        add(GizmoShape::Box {
            center,
            rotation,
            size,
            color: color_or_default(color)?,
        })
    }
    /// A sphere outline of `radius` around `center`.
    pub fn draw_sphere(center: [f32; 3], radius: f32, color: Option<[f32; 4]>) -> Result<(), GizmoDrawError> {
        finite(center)?;
        finite([radius])?;
        add(GizmoShape::Sphere {
            center,
            radius,
            color: color_or_default(color)?,
        })
    }
    /// A directional arrow from `from` to `to` with arrowhead size `head_size`.
    pub fn draw_arrow(
        from: [f32; 3],
        to: [f32; 3],
        head_size: f32,
        color: Option<[f32; 4]>,
    ) -> Result<(), GizmoDrawError> {
        finite(from)?;
        finite(to)?;
        finite([head_size])?;
        add(GizmoShape::Arrow {
            from,
            to,
            head_size,
            color: color_or_default(color)?,
        })
    }
    /// A planar arc around `center` sweeping `angle` radians from `from_dir` around `normal`.
    pub fn draw_arc(
        center: [f32; 3],
        normal: [f32; 3],
        from_dir: [f32; 3],
        radius: f32,
        angle: f32,
        color: Option<[f32; 4]>,
    ) -> Result<(), GizmoDrawError> {
        finite(center)?;
        non_zero(normal, "normal")?;
        non_zero(from_dir, "from_dir")?;
        finite([radius, angle])?;
        add(GizmoShape::Arc {
            center,
            normal,
            from_dir,
            radius,
            angle,
            color: color_or_default(color)?,
        })
    }
    /// A capsule wireframe around `center` turned by `rotation`.
    pub fn draw_capsule(
        center: [f32; 3],
        rotation: [f32; 4],
        radius: f32,
        height: f32,
        color: Option<[f32; 4]>,
    ) -> Result<(), GizmoDrawError> {
        finite(center)?;
        non_zero(rotation, "rotation")?;
        finite([radius, height])?;
        add(GizmoShape::Capsule {
            center,
            rotation,
            radius,
            height,
            color: color_or_default(color)?,
        })
    }
    /// A cylinder wireframe around `center` turned by `rotation`.
    pub fn draw_cylinder(
        center: [f32; 3],
        rotation: [f32; 4],
        radius: f32,
        height: f32,
        color: Option<[f32; 4]>,
    ) -> Result<(), GizmoDrawError> {
        finite(center)?;
        non_zero(rotation, "rotation")?;
        finite([radius, height])?;
        add(GizmoShape::Cylinder {
            center,
            rotation,
            radius,
            height,
            color: color_or_default(color)?,
        })
    }
    /// A cone wireframe from `tip` along `direction` with base `radius` and `height`.
    pub fn draw_cone(
        tip: [f32; 3],
        direction: [f32; 3],
        radius: f32,
        height: f32,
        color: Option<[f32; 4]>,
    ) -> Result<(), GizmoDrawError> {
        finite(tip)?;
        non_zero(direction, "direction")?;
        finite([radius, height])?;
        add(GizmoShape::Cone {
            tip,
            direction,
            radius,
            height,
            color: color_or_default(color)?,
        })
    }
    /// A connected sequence of world-space points, optionally closed into a loop.
    pub fn draw_polyline(points: &[[f32; 3]], closed: bool, color: Option<[f32; 4]>) -> Result<(), GizmoDrawError> {
        for &point in points {
            finite(point)?;
        }
        add(GizmoShape::Polyline {
            points: points.to_vec(),
            closed,
            color: color_or_default(color)?,
        })
    }
    /// A 3D crosshair at `center` with arm length `size`.
    pub fn draw_cross(center: [f32; 3], size: f32, color: Option<[f32; 4]>) -> Result<(), GizmoDrawError> {
        finite(center)?;
        finite([size])?;
        add(GizmoShape::Cross {
            center,
            length: size,
            color: color_or_default(color)?,
        })
    }
    /// An RGB coordinate triad at `origin`, oriented by `rotation`, with arm `length`.
    pub fn draw_axes(origin: [f32; 3], rotation: [f32; 4], length: f32) -> Result<(), GizmoDrawError> {
        finite(origin)?;
        non_zero(rotation, "rotation")?;
        finite([length])?;
        add(GizmoShape::Axes {
            origin,
            rotation,
            length,
        })
    }
    /// A screen-sized marker (`"circle"`, `"ring"`, `"square"`, `"diamond"`, `"cross"`, `"triangle"`).
    pub fn draw_marker(
        position: [f32; 3],
        size_px: f32,
        shape: &str,
        color: Option<[f32; 4]>,
    ) -> Result<(), GizmoDrawError> {
        finite(position)?;
        finite([size_px])?;
        add(GizmoShape::Marker {
            position,
            size_px,
            shape: shape.to_owned(),
            color: color_or_default(color)?,
        })
    }
    /// A world-anchored editor label at `position`.
    pub fn draw_label(position: [f32; 3], text: &str, color: Option<[f32; 4]>) -> Result<(), GizmoDrawError> {
        finite(position)?;
        add(GizmoShape::Label {
            position,
            text: text.to_owned(),
            color: color_or_default(color)?,
        })
    }
}

fn finite<const N: usize>(values: [f32; N]) -> Result<(), GizmoDrawError> {
    if values.iter().all(|value| value.is_finite()) {
        Ok(())
    } else {
        Err(GizmoDrawError::NonFiniteValue)
    }
}

fn non_zero<const N: usize>(values: [f32; N], field: &'static str) -> Result<(), GizmoDrawError> {
    finite(values)?;
    if values.iter().any(|value| *value != 0.0) {
        Ok(())
    } else {
        Err(GizmoDrawError::ZeroVector { field })
    }
}

/// The color a shape takes when it names none: the editor theme's text
/// color, the same a dragged handle takes.
pub(crate) const DEFAULT_COLOR: [f32; 4] = crate::handles::ACTIVE_COLOR;

fn color_or_default(color: Option<[f32; 4]>) -> Result<[f32; 4], GizmoDrawError> {
    let color = color.unwrap_or(DEFAULT_COLOR);
    finite(color)?;
    Ok(color)
}

fn add(shape: GizmoShape) -> Result<(), GizmoDrawError> {
    DRAWING.with(|drawing| {
        // SAFETY: Only collect() sets this pointer. Its private scope owns the
        // box on this thread and restores the previous pointer before dropping.
        let drawing = unsafe { drawing.get().as_ref() }.ok_or(GizmoDrawError::OutsideDrawCallback)?;
        drawing.borrow_mut().push(shape);
        Ok(())
    })
}

struct DrawScope {
    previous: *const RefCell<Vec<GizmoShape>>,
    drawing: Box<RefCell<Vec<GizmoShape>>>,
}
impl Drop for DrawScope {
    fn drop(&mut self) {
        DRAWING.with(|drawing| drawing.set(self.previous));
    }
}

#[derive(Debug)]
enum GizmoFieldsError {
    NotTable,
    InvalidNumber,
    IntegerOutOfRange,
    NullValue,
    Encode(acacia_binary::BinaryError),
    Parse(AuthoredFieldError),
}

impl fmt::Display for GizmoFieldsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotTable => f.write_str("Gizmo fields must be an authored table"),
            Self::InvalidNumber => f.write_str("Invalid authored number"),
            Self::IntegerOutOfRange => f.write_str("Authored integer is out of range"),
            Self::NullValue => f.write_str("Null is not an authored script field value"),
            Self::Encode(error) => fmt::Display::fmt(error, f),
            Self::Parse(error) => fmt::Display::fmt(error, f),
        }
    }
}

impl std::error::Error for GizmoFieldsError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Encode(error) => Some(error),
            Self::Parse(error) => Some(error),
            Self::NotTable | Self::InvalidNumber | Self::IntegerOutOfRange | Self::NullValue => None,
        }
    }
}

#[derive(Debug)]
enum GizmoCollectError {
    NotDeclared,
    MissingCallback,
    Fields(GizmoFieldsError),
    CallbackPanicked(String),
}

impl fmt::Display for GizmoCollectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotDeclared => f.write_str("The gizmo drawer is not declared in this editor image"),
            Self::MissingCallback => f.write_str("The gizmo drawer has no executable callback"),
            Self::Fields(error) => fmt::Display::fmt(error, f),
            Self::CallbackPanicked(panic) => f.write_str(panic),
        }
    }
}

impl std::error::Error for GizmoCollectError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Fields(error) => Some(error),
            Self::NotDeclared | Self::MissingCallback | Self::CallbackPanicked(_) => None,
        }
    }
}

impl From<GizmoFieldsError> for GizmoCollectError {
    fn from(error: GizmoFieldsError) -> Self {
        Self::Fields(error)
    }
}

fn collect(draw: impl FnOnce() -> Result<(), GizmoCollectError>) -> Result<Vec<GizmoShape>, GizmoCollectError> {
    let drawing = Box::<RefCell<Vec<GizmoShape>>>::default();
    let previous = DRAWING.with(|slot| slot.replace(&*drawing));
    let scope = DrawScope { previous, drawing };
    super::session::catch_panic(draw, GizmoCollectError::CallbackPanicked)?;
    Ok(scope.drawing.take())
}

pub(crate) fn draw_batch(
    plugins: &crate::plugins::PluginScope,
    arguments: &Value,
) -> Result<Value, crate::EditorSessionError> {
    let batch: GizmoBatch =
        serde_json::from_value(arguments.clone()).map_err(crate::EditorSessionError::DecodeArguments)?;
    let mut shapes = Vec::new();
    let mut errors = Vec::new();
    for run in batch.runs {
        let declaration = plugins.declarations().find_map(|entry| match entry.kind {
            EditorDeclarationKind::GizmoDrawer(drawer)
                if drawer.component == batch.component
                    && drawer.type_name == run.type_name
                    && drawer.method == run.method =>
            {
                Some((entry.plugin, drawer))
            }
            _ => None,
        });
        let callback = declaration.and_then(|(plugin, _)| {
            EDITOR_GIZMO_CALLBACKS.iter().find(|callback| {
                callback.plugin == plugin && callback.type_name == run.type_name && callback.method == run.method
            })
        });
        for index in run.targets {
            let target = batch
                .targets
                .get(index)
                .ok_or(crate::EditorSessionError::GizmoTargetOutOfRange { index })?;
            let result = collect(|| {
                let (_, drawer) = declaration.ok_or(GizmoCollectError::NotDeclared)?;
                if if target.selected {
                    !drawer.selected
                } else {
                    !drawer.not_selected
                } {
                    return Ok(());
                }
                let callback = callback.ok_or(GizmoCollectError::MissingCallback)?;
                let fields = fields(&target.fields)?;
                let input = GizmoInput {
                    node: &target.node,
                    position: target.position,
                    rotation: target.rotation,
                    scale: target.scale,
                    fields: &fields,
                };
                (callback.invoke)(
                    input,
                    if target.selected {
                        GizmoType::SELECTED
                    } else {
                        GizmoType::NOT_SELECTED
                    },
                );
                Ok(())
            });
            match result {
                Ok(drawn) => shapes.extend(drawn),
                Err(error) => errors.push(format!(
                    "Gizmo drawer '{}.{}' for node '{}' failed: {error}",
                    run.type_name, run.method, target.node
                )),
            }
        }
    }
    serde_json::to_value(GizmoBatchResult { shapes, errors }).map_err(crate::EditorSessionError::EncodeResponse)
}

fn fields(value: &Value) -> Result<AuthoredScriptFields, GizmoFieldsError> {
    let Value::Object(fields) = value else {
        return Err(GizmoFieldsError::NotTable);
    };
    let fields = fields
        .iter()
        .map(|(name, value)| Ok((name.clone(), authored(value)?)))
        .collect::<Result<Table, GizmoFieldsError>>()?;
    let bytes = encode_table(&fields).map_err(GizmoFieldsError::Encode)?;
    AuthoredScriptFields::parse(&bytes).map_err(GizmoFieldsError::Parse)
}

fn authored(value: &Value) -> Result<__private::Value, GizmoFieldsError> {
    Ok(match value {
        Value::Bool(value) => __private::Value::Boolean(*value),
        Value::String(value) => __private::Value::String(value.clone()),
        Value::Number(value) => {
            if let Some(integer) = value.as_i64() {
                __private::Value::Integer(integer)
            } else if value.is_f64() {
                __private::Value::Float(value.as_f64().ok_or(GizmoFieldsError::InvalidNumber)?)
            } else {
                return Err(GizmoFieldsError::IntegerOutOfRange);
            }
        }
        Value::Array(values) => __private::Value::Array(values.iter().map(authored).collect::<Result<_, _>>()?),
        Value::Object(values) => __private::Value::Table(
            values
                .iter()
                .map(|(key, value)| Ok((key.clone(), authored(value)?)))
                .collect::<Result<_, GizmoFieldsError>>()?,
        ),
        Value::Null => return Err(GizmoFieldsError::NullValue),
    })
}
