//! What a field's descriptor attributes ask of its Inspector row. A C# field
//! attribute and the matching Rust `#[field(..)]` argument lower to the same
//! attribute name and arguments, so component and script fields read alike.

use std::collections::HashMap;

use acacia_api_desc::{FieldDescriptor, FieldType};
use acacia_binary::Value;

use super::InspectorField;
use acacia_editor_protocol::field_path::FieldPathSeg;

/// What a field's descriptor attributes ask of its Inspector rows beyond
/// their label and place.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FieldHints {
    /// The field's `Tooltip`, shown while the pointer rests on its label;
    /// empty when it has none.
    pub tooltip: String,
    /// The field's `Range`, which its row slides between, or each element's
    /// row of an array of numbers.
    pub range: Option<FieldRange>,
    /// The labels of the `Group` foldouts the row sits in, the outermost
    /// first: a `Group` inside a nested table opens within the table's own.
    /// Empty outside a foldout.
    pub foldout: Vec<String>,
}

impl FieldHints {
    /// The hints `field`'s attributes give its rows.
    pub(crate) fn of(field: &FieldDescriptor) -> Self {
        Self {
            tooltip: argument(field, "Tooltip", "text")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            range: FieldRange::of(field),
            foldout: Vec::new(),
        }
    }
}

/// A number field's `Range`: its row slides between the bounds, and a value
/// set outside them is clamped to them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FieldRange {
    pub min: f64,
    pub max: f64,
    /// The field holds whole numbers, which its slider steps between.
    pub whole: bool,
}

// `FieldRange::of` only builds finite bounds, so every range equals itself.
impl Eq for FieldRange {}

impl FieldRange {
    /// The range `field`'s `Range` attribute gives it: a number, or an array
    /// of numbers whose every element it bounds, as Unity's does, with finite
    /// bounds, the lower first.
    pub(super) fn of(field: &FieldDescriptor) -> Option<Self> {
        let ty = match &field.ty {
            FieldType::Array { element } => element.as_ref(),
            ty => ty,
        };
        let whole = matches!(
            ty,
            FieldType::I8
                | FieldType::I16
                | FieldType::I32
                | FieldType::I64
                | FieldType::U8
                | FieldType::U16
                | FieldType::U32
                | FieldType::U64
        );
        let number = whole || matches!(ty, FieldType::F32 | FieldType::F64);
        let bound = |name| {
            argument(field, "Range", name)?
                .as_f64()
                .filter(|bound| bound.is_finite())
        };
        let (min, max) = (bound("min")?, bound("max")?);
        (number && min <= max).then_some(Self { min, max, whole })
    }

    /// `value` clamped into the range; an integer into the whole numbers in
    /// it, and left as it is when the range holds none.
    pub(super) fn clamp(self, value: Value) -> Value {
        match value {
            Value::Float(value) => Value::Float(value.clamp(self.min, self.max)),
            Value::Integer(value) => {
                let (low, high) = (self.min.ceil(), self.max.floor());
                if low > high {
                    Value::Integer(value)
                } else {
                    Value::Integer(value.clamp(low as i64, high as i64))
                }
            }
            Value::String(_) if self.whole => match acacia_binary::value_to_u64(&value) {
                Some(parsed) => {
                    let (low, high) = (self.min.ceil(), self.max.floor());
                    if low > high {
                        value
                    } else {
                        let clamp_bound = |bound: f64| {
                            if bound <= 0.0 {
                                0
                            } else if bound >= u64::MAX as f64 {
                                u64::MAX
                            } else {
                                bound as u64
                            }
                        };
                        acacia_binary::u64_to_value(parsed.clamp(clamp_bound(low), clamp_bound(high)))
                    }
                }
                None => value,
            },
            value => value,
        }
    }
}

/// `value` clamped into the `Range` of the field `path` ends at among
/// `fields`, when that field is a ranged number or `path` names an element
/// of a ranged array.
pub(super) fn clamp_to_range(fields: &[FieldDescriptor], path: &[FieldPathSeg], value: Value) -> Value {
    match field_at(fields, path).and_then(FieldRange::of) {
        Some(range) => range.clamp(value),
        None => value,
    }
}

/// Clamp `value` into any `Range` declared for `path` among `fields`, then
/// normalize `f32`-backed values for `leaf_ty`.
pub(super) fn clamp_and_normalize_field_value(
    fields: &[FieldDescriptor],
    path: &[FieldPathSeg],
    leaf_ty: &FieldType,
    value: Value,
) -> Value {
    let clamped = clamp_to_range(fields, path, value);
    acacia_node::normalize_component_field_value(leaf_ty, &clamped)
}

/// The field `path` ends at among `fields`: the last field it names, where
/// an index steps into an array's elements.
pub(super) fn field_at<'a>(fields: &'a [FieldDescriptor], path: &[FieldPathSeg]) -> Option<&'a FieldDescriptor> {
    let (FieldPathSeg::Key(root), rest) = path.split_first()? else {
        return None;
    };
    let mut field = fields.iter().find(|field| &field.name == root)?;
    let mut ty = &field.ty;
    for segment in rest {
        match (segment, ty) {
            (FieldPathSeg::Key(key), FieldType::Table { fields }) => {
                field = fields.iter().find(|field| &field.name == key)?;
                ty = &field.ty;
            }
            (FieldPathSeg::Index(_), FieldType::Array { element }) => ty = element,
            _ => return None,
        }
    }
    Some(field)
}

/// The label a field's row shows: its `InspectorName`, else its display
/// name, else its name.
pub(crate) fn field_label(field: &FieldDescriptor) -> &str {
    argument(field, "InspectorName", "displayName")
        .and_then(serde_json::Value::as_str)
        .filter(|label| !label.is_empty())
        .unwrap_or(if field.display_name.is_empty() {
            &field.name
        } else {
            &field.display_name
        })
}

/// `fields` in the order their rows show: by `InspectorOrder`, lowest first,
/// a field without one at 0, and fields that tie in declaration order.
pub(crate) fn ordered<'a>(fields: impl IntoIterator<Item = &'a FieldDescriptor>) -> Vec<&'a FieldDescriptor> {
    let mut fields = fields.into_iter().collect::<Vec<_>>();
    fields.sort_by_key(|field| {
        argument(field, "InspectorOrder", "order")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(0)
    });
    fields
}

/// Places each of `rows` in the `Group` foldouts its field sits in among
/// `fields`, the fields in the order their rows show. A `Group` opens a
/// foldout that holds the fields after it until one marked `EndGroup`, which
/// it still holds, or the next `Group`. A row of a nested table sits in the
/// foldout its table does, and in one a `Group` among the table's fields
/// opens, which the table's end closes.
pub(crate) fn place_in_foldouts(rows: &mut [InspectorField], fields: &[&FieldDescriptor]) {
    let mut foldouts = HashMap::new();
    map_foldouts(&mut foldouts, "", &[], fields);
    for row in rows {
        let mut key = row.field_key.as_str();
        loop {
            if let Some(path) = foldouts.get(key) {
                row.hints.foldout.clone_from(path);
                break;
            }
            match key.rfind(['.', '[']) {
                Some(end) => key = &key[..end],
                None => break,
            }
        }
    }
}

/// Maps the key of each of `fields`, the fields of the table at `table`
/// (empty for the top level) that sits in the foldouts `outer`, and of each
/// field of a table among them, to the foldouts its rows sit in.
pub(crate) fn map_foldouts(
    foldouts: &mut HashMap<String, Vec<String>>,
    table: &str,
    outer: &[String],
    fields: &[&FieldDescriptor],
) {
    let mut open = None;
    for field in fields {
        if let Some(label) = argument(field, "Group", "label").and_then(serde_json::Value::as_str) {
            open = Some(label);
        }
        let mut path = outer.to_vec();
        path.extend(open.map(str::to_owned));
        let key = if table.is_empty() {
            field.name.clone()
        } else {
            format!("{table}.{}", field.name)
        };
        if let FieldType::Table { fields: children } = &field.ty {
            let children = ordered(children.iter().filter(|child| child.visibility.editor_visible));
            map_foldouts(foldouts, &key, &path, &children);
        }
        foldouts.insert(key, path);
        if field.attributes.iter().any(|attribute| attribute.name == "EndGroup") {
            open = None;
        }
    }
}

/// The fold key of the foldout at `path`, its label and those of the
/// foldouts it sits in, in the section `section` folds by.
pub(crate) fn foldout_key(section: &str, path: &[String]) -> String {
    format!("{section}/{}", path.join("/"))
}

fn argument<'a>(field: &'a FieldDescriptor, attribute: &str, argument: &str) -> Option<&'a serde_json::Value> {
    field
        .attributes
        .iter()
        .find(|candidate| candidate.name == attribute)?
        .arguments
        .get(argument)
}
