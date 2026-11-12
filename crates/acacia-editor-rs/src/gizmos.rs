use std::cell::{Cell, RefCell};

use acacia_script_rs::{
    __private::{self, AuthoredScriptFields, Table, encode_table},
    editor::{EDITOR_GIZMO_CALLBACKS, EditorDeclarationKind, GizmoInput, GizmoType},
};
use serde::Deserialize;
use serde_json::{Value, json};

pub use acacia_script_rs::editor::GizmoTarget;

thread_local! {
    static DRAWING: Cell<*const RefCell<Vec<Value>>> = const { Cell::new(std::ptr::null()) };
}

pub struct EditorGizmos;

impl EditorGizmos {
    pub fn draw_line(from: [f32; 3], to: [f32; 3], color: Option<[f32; 4]>) -> Result<(), String> {
        finite(from)?;
        finite(to)?;
        add(json!({"kind": "line", "from": from, "to": to, "color": color_or_white(color)?}))
    }
    pub fn draw_wire_cube(
        center: [f32; 3],
        size: [f32; 3],
        color: Option<[f32; 4]>,
    ) -> Result<(), String> {
        finite(center)?;
        finite(size)?;
        add(
            json!({"kind": "wireCube", "center": center, "size": size, "color": color_or_white(color)?}),
        )
    }
    pub fn draw_wire_sphere(
        center: [f32; 3],
        radius: f32,
        color: Option<[f32; 4]>,
    ) -> Result<(), String> {
        finite(center)?;
        finite([radius])?;
        add(
            json!({"kind": "wireSphere", "center": center, "radius": radius, "color": color_or_white(color)?}),
        )
    }
    /// A `size` box around `center` turned by `rotation`, a quaternion as
    /// x, y, z, w.
    pub fn draw_wire_box(
        center: [f32; 3],
        rotation: [f32; 4],
        size: [f32; 3],
        color: Option<[f32; 4]>,
    ) -> Result<(), String> {
        finite(center)?;
        non_zero(rotation, "rotation")?;
        finite(size)?;
        add(
            json!({"kind": "wireBox", "center": center, "rotation": rotation, "size": size, "color": color_or_white(color)?}),
        )
    }
    /// A circle of `radius` around `center` in the plane facing `normal`.
    pub fn draw_wire_disc(
        center: [f32; 3],
        normal: [f32; 3],
        radius: f32,
        color: Option<[f32; 4]>,
    ) -> Result<(), String> {
        finite(center)?;
        non_zero(normal, "normal")?;
        finite([radius])?;
        add(
            json!({"kind": "wireDisc", "center": center, "normal": normal, "radius": radius, "color": color_or_white(color)?}),
        )
    }
    /// A `size` rectangle around `center` in the local XY plane of
    /// `rotation`, facing its +Z.
    pub fn draw_wire_rect(
        center: [f32; 3],
        rotation: [f32; 4],
        size: [f32; 2],
        color: Option<[f32; 4]>,
    ) -> Result<(), String> {
        finite(center)?;
        non_zero(rotation, "rotation")?;
        finite(size)?;
        add(
            json!({"kind": "wireRect", "center": center, "rotation": rotation, "size": size, "color": color_or_white(color)?}),
        )
    }
    /// A marker of fixed screen size at `position`.
    pub fn draw_point(position: [f32; 3], color: Option<[f32; 4]>) -> Result<(), String> {
        finite(position)?;
        add(json!({"kind": "point", "position": position, "color": color_or_white(color)?}))
    }
}

fn finite<const N: usize>(values: [f32; N]) -> Result<(), String> {
    if values.iter().all(|value| value.is_finite()) {
        Ok(())
    } else {
        Err("Gizmo geometry and colors must be finite".into())
    }
}

fn non_zero<const N: usize>(values: [f32; N], name: &str) -> Result<(), String> {
    finite(values)?;
    if values.iter().any(|value| *value != 0.0) {
        Ok(())
    } else {
        Err(format!("A gizmo {name} must not be zero"))
    }
}

fn color_or_white(color: Option<[f32; 4]>) -> Result<[f32; 4], String> {
    let color = color.unwrap_or([1.0; 4]);
    finite(color)?;
    Ok(color)
}

fn add(shape: Value) -> Result<(), String> {
    DRAWING.with(|drawing| {
        // SAFETY: Only collect() sets this pointer. Its private scope owns the
        // box on this thread and restores the previous pointer before dropping.
        let drawing = unsafe { drawing.get().as_ref() }
            .ok_or("EditorGizmos draws only inside a #[draw_gizmo] method.")?;
        drawing.borrow_mut().push(shape);
        Ok(())
    })
}

struct DrawScope {
    previous: *const RefCell<Vec<Value>>,
    drawing: Box<RefCell<Vec<Value>>>,
}
impl Drop for DrawScope {
    fn drop(&mut self) {
        DRAWING.with(|drawing| drawing.set(self.previous));
    }
}

fn collect(draw: impl FnOnce() -> Result<(), String>) -> Result<Vec<Value>, String> {
    let drawing = Box::<RefCell<Vec<Value>>>::default();
    let previous = DRAWING.with(|slot| slot.replace(&*drawing));
    let scope = DrawScope { previous, drawing };
    super::session::catch_callback(|| {
        draw()?;
        Ok(String::new())
    })?;
    Ok(scope.drawing.take())
}

#[derive(Deserialize)]
struct Batch {
    component: String,
    targets: Vec<Target>,
    runs: Vec<Run>,
}
#[derive(Deserialize)]
struct Target {
    node: String,
    selected: bool,
    position: [f32; 3],
    rotation: [f32; 4],
    scale: [f32; 3],
    fields: Value,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Run {
    type_name: String,
    method: String,
    targets: Vec<usize>,
}

pub(crate) fn draw_batch(
    plugins: &crate::plugins::PluginScope,
    arguments: &Value,
) -> Result<Value, String> {
    let batch: Batch =
        serde_json::from_value(arguments.clone()).map_err(|error| error.to_string())?;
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
                callback.plugin == plugin
                    && callback.type_name == run.type_name
                    && callback.method == run.method
            })
        });
        for index in run.targets {
            let target = batch
                .targets
                .get(index)
                .ok_or("Gizmo target index is out of range")?;
            let result = collect(|| {
                let (_, drawer) =
                    declaration.ok_or("The gizmo drawer is not declared in this editor image")?;
                if if target.selected {
                    !drawer.selected
                } else {
                    !drawer.not_selected
                } {
                    return Ok(());
                }
                let callback = callback.ok_or("The gizmo drawer has no executable callback")?;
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
    Ok(json!({"shapes": shapes, "errors": errors}))
}

fn fields(value: &Value) -> Result<AuthoredScriptFields, String> {
    let Value::Object(fields) = value else {
        return Err("Gizmo fields must be an authored table".into());
    };
    let fields = fields
        .iter()
        .map(|(name, value)| Ok((name.clone(), authored(value)?)))
        .collect::<Result<Table, String>>()?;
    let bytes = encode_table(&fields).map_err(|error| error.to_string())?;
    AuthoredScriptFields::parse(&bytes).map_err(|error| error.to_string())
}

fn authored(value: &Value) -> Result<__private::Value, String> {
    Ok(match value {
        Value::Bool(value) => __private::Value::Boolean(*value),
        Value::String(value) => __private::Value::String(value.clone()),
        Value::Number(value) => {
            if let Some(integer) = value.as_i64() {
                __private::Value::Integer(integer)
            } else if value.is_f64() {
                __private::Value::Float(value.as_f64().ok_or("Invalid authored number")?)
            } else {
                return Err("Authored integer is out of range".into());
            }
        }
        Value::Array(values) => {
            __private::Value::Array(values.iter().map(authored).collect::<Result<_, _>>()?)
        }
        Value::Object(values) => __private::Value::Table(
            values
                .iter()
                .map(|(key, value)| Ok((key.clone(), authored(value)?)))
                .collect::<Result<_, String>>()?,
        ),
        Value::Null => return Err("Null is not an authored script field value".into()),
    })
}
