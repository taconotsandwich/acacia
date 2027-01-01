//! The fields of each inverse kinematics kind, as rows an editor can show, and
//! the single property write each edit of a row comes down to.
//!
//! A row's path names where its value lives: `<property>`, `<property>/<index>`,
//! `<property>/<index>/<field>` and, for an axis limit,
//! `<property>/<index>/<field>/<part>`. Property keys hold no `/`.

use acacia_graph::{DescriptorKey, GraphListValue, GraphMapValue, GraphNode, GraphValue, VariableId, descriptor};

use super::super::keys::AnimationGraphDescriptorKeys as Keys;
use super::super::values::property;
use super::fields::{Field, Spec, U16_MAX, fields};

const STALE: &str = "That field no longer exists.";
const LIMITS: &[&str] = &["free", "locked", "limited"];

/// How a row's value is edited.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum IKRowKind {
    /// A bone of the graph's skeleton, by index.
    Bone,
    /// A graph variable of one data type.
    Variable {
        data_type: &'static str,
        required: bool,
    },
    Number,
    Integer,
    Toggle,
    Choice(&'static [&'static str]),
    /// Three numbers.
    Vector,
    /// A list's heading; [`IKEdit::Add`] appends to it.
    List,
    /// The heading of one list element that has fields of its own.
    Item,
}

/// One editable line of an inverse kinematics node.
#[derive(Clone, Debug, PartialEq)]
pub struct IKRow {
    pub path: String,
    /// The label beside the value.
    pub label: String,
    /// The label with the list element it belongs to, for a message.
    pub title: String,
    pub kind: IKRowKind,
    /// How far the row sits below a list.
    pub depth: u8,
    /// The value as an edit takes it back: a bone index, a variable id, a number.
    /// Empty for a reference that is unset.
    pub value: String,
    /// Whether [`IKEdit::Remove`] takes this row out of its list.
    pub removable: bool,
}

/// A change to one row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IKEdit<'a> {
    /// Set the row to `value`, in the form [`IKRow::value`] has. Empty clears it.
    Set {
        path: &'a str,
        value: &'a str,
    },
    Add {
        path: &'a str,
    },
    Remove {
        path: &'a str,
    },
}

/// The whole property an edit rewrites; `None` removes it.
#[derive(Clone, Debug, PartialEq)]
pub struct IKPropertyEdit {
    pub property: DescriptorKey,
    pub value: Option<GraphValue>,
}

/// The rows of an inverse kinematics node, empty for any other node.
pub fn ik_rows(node: &GraphNode) -> Vec<IKRow> {
    let mut rows = Vec::new();
    for field in fields(node.kind.key.as_str()) {
        push_field(&mut rows, *field, property(node, field.key), field.key, "", 0);
    }
    rows
}

fn push_field(rows: &mut Vec<IKRow>, field: Field, value: Option<&GraphValue>, path: &str, prefix: &str, depth: u8) {
    let title = format!("{prefix}{}", field.label);
    let row = |kind, text: String| IKRow {
        path: path.to_owned(),
        label: field.label.to_owned(),
        title: title.clone(),
        kind,
        depth,
        value: text,
        removable: false,
    };
    let list = |value: Option<&GraphValue>| match value {
        Some(GraphValue::List(list)) => list.values.clone(),
        _ => Vec::new(),
    };
    match field.spec {
        Spec::Bones | Spec::Numbers | Spec::Chain => {
            let values = list(value);
            let is_bone = !matches!(field.spec, Spec::Numbers);
            let chain = matches!(field.spec, Spec::Chain);
            let count = if chain { 3 } else { values.len() };
            let heading = if chain { IKRowKind::Item } else { IKRowKind::List };
            rows.push(row(heading, String::new()));
            for index in 0..count {
                let item = values.get(index);
                let label = match (chain, index) {
                    (true, 0) => "Root".to_owned(),
                    (true, 1) => "Mid".to_owned(),
                    (true, _) => "Tip".to_owned(),
                    (false, _) => {
                        format!("{} {}", if is_bone { "Bone" } else { "Weight" }, index + 1)
                    }
                };
                rows.push(IKRow {
                    path: format!("{path}/{index}"),
                    title: format!("{title} {label}"),
                    label,
                    kind: if is_bone { IKRowKind::Bone } else { IKRowKind::Number },
                    depth: depth + 1,
                    value: scalar_text(item),
                    removable: !chain,
                });
            }
        }
        Spec::Records(record) => {
            let values = list(value);
            rows.push(row(IKRowKind::List, String::new()));
            for (index, item) in values.iter().enumerate() {
                let item_path = format!("{path}/{index}");
                let label = format!("{} {}", record.item, index + 1);
                rows.push(IKRow {
                    path: item_path.clone(),
                    title: label.clone(),
                    label: label.clone(),
                    kind: IKRowKind::Item,
                    depth: depth + 1,
                    value: String::new(),
                    removable: true,
                });
                let GraphValue::Map(map) = item else {
                    continue;
                };
                for field in record.fields {
                    push_field(
                        rows,
                        *field,
                        map.values.get(field.key),
                        &format!("{item_path}/{}", field.key),
                        &format!("{label} "),
                        depth + 2,
                    );
                }
            }
        }
        Spec::Limit => {
            let map = match value {
                Some(GraphValue::Map(map)) => Some(map),
                _ => None,
            };
            let kind = match map.and_then(|map| map.values.get("kind")) {
                Some(GraphValue::String(kind)) => kind.clone(),
                _ => "free".to_owned(),
            };
            let limited = kind == "limited";
            rows.push(row(IKRowKind::Choice(LIMITS), kind));
            if !limited {
                return;
            }
            for (part, label) in [("min", "Minimum (Radians)"), ("max", "Maximum (Radians)")] {
                rows.push(IKRow {
                    path: format!("{path}/{part}"),
                    label: label.to_owned(),
                    title: format!("{title} {label}"),
                    kind: IKRowKind::Number,
                    depth: depth + 1,
                    value: scalar_text(map.and_then(|map| map.values.get(part))),
                    removable: false,
                });
            }
        }
        Spec::Bone => rows.push(row(IKRowKind::Bone, scalar_text(value))),
        Spec::Variable(data_type) => rows.push(row(
            IKRowKind::Variable {
                data_type,
                required: true,
            },
            scalar_text(value),
        )),
        Spec::OptionalVariable(data_type) => rows.push(row(
            IKRowKind::Variable {
                data_type,
                required: false,
            },
            scalar_text(value),
        )),
        Spec::Number(default) => {
            let text = value.map_or_else(|| default.to_string(), |value| scalar_text(Some(value)));
            rows.push(row(IKRowKind::Number, text));
        }
        Spec::Integer(default, _) => {
            let text = value.map_or_else(|| default.to_string(), |value| scalar_text(Some(value)));
            rows.push(row(IKRowKind::Integer, text));
        }
        Spec::Toggle(default) => {
            let text = value.map_or_else(|| default.to_string(), |value| scalar_text(Some(value)));
            rows.push(row(IKRowKind::Toggle, text));
        }
        Spec::Choice(choices) => {
            let text = value.map_or_else(|| choices[0].to_owned(), |value| scalar_text(Some(value)));
            rows.push(row(IKRowKind::Choice(choices), text));
        }
        Spec::Vector => {
            let text = match value {
                Some(GraphValue::Vec3([x, y, z])) => format!("{x}, {y}, {z}"),
                _ => "0, 0, 0".to_owned(),
            };
            rows.push(row(IKRowKind::Vector, text));
        }
    }
}

fn scalar_text(value: Option<&GraphValue>) -> String {
    match value {
        Some(GraphValue::U64(value)) => value.to_string(),
        Some(GraphValue::I64(value)) => value.to_string(),
        Some(GraphValue::F64(value)) => value.to_string(),
        Some(GraphValue::Bool(value)) => value.to_string(),
        Some(GraphValue::String(value)) => value.clone(),
        Some(GraphValue::Variable(id)) if !id.is_nil() => id.to_string(),
        _ => String::new(),
    }
}

/// Error returned when applying an [`IKEdit`] to an inverse kinematics graph node.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum IKEditError {
    #[error("{STALE}")]
    StaleField,
    #[error("Enter a value.")]
    EmptyValue,
    #[error("Unknown limit '{0}'.")]
    UnknownLimit(String),
    #[error("'{0}' is not a finite number.")]
    InvalidNumber(String),
    #[error("Enter a whole number from 0 to {max}.")]
    InvalidInteger { max: u64 },
    #[error("That variable no longer exists.")]
    InvalidVariable,
    #[error("Choose one of {}.", .0.join(", "))]
    InvalidChoice(&'static [&'static str]),
    #[error("Enter three numbers.")]
    InvalidVector,
}

/// The write `edit` comes down to on `node`, refusing a value its field cannot
/// hold and a path that no longer names a field.
pub fn ik_edit(node: &GraphNode, edit: IKEdit<'_>) -> Result<IKPropertyEdit, IKEditError> {
    let path = match edit {
        IKEdit::Set { path, .. } | IKEdit::Add { path } | IKEdit::Remove { path } => path,
    };
    let mut segments = path.split('/');
    let key = segments.next().ok_or(IKEditError::StaleField)?;
    let rest: Vec<&str> = segments.collect();
    let field = fields(node.kind.key.as_str())
        .iter()
        .find(|field| field.key == key)
        .ok_or(IKEditError::StaleField)?;
    let mut value = property(node, key).cloned();
    match edit {
        IKEdit::Set { value: text, .. } => set(&mut value, field.spec, &rest, text)?,
        IKEdit::Add { .. } => add(&mut value, field.spec, &rest)?,
        IKEdit::Remove { .. } => remove(&mut value, field.spec, &rest)?,
    }
    Ok(IKPropertyEdit {
        property: DescriptorKey::new(key).map_err(|_| IKEditError::StaleField)?,
        value,
    })
}

/// What a list of `spec` is made of, for a new list.
fn element_type(spec: Spec) -> Option<&'static str> {
    match spec {
        Spec::Bones | Spec::Chain => Some(Keys::TYPE_BONE),
        Spec::Numbers => Some(Keys::TYPE_FLOAT),
        Spec::Records(record) => Some(record.element_type),
        _ => None,
    }
}

fn list_of(value: &mut Option<GraphValue>, spec: Spec) -> Result<&mut Vec<GraphValue>, IKEditError> {
    let element = element_type(spec).ok_or(IKEditError::StaleField)?;
    let value = value.get_or_insert_with(|| {
        GraphValue::List(GraphListValue {
            element_type: descriptor(element).expect("static animation type"),
            values: Vec::new(),
        })
    });
    match value {
        GraphValue::List(list) => Ok(&mut list.values),
        _ => Err(IKEditError::StaleField),
    }
}

fn index_of(segment: &str) -> Result<usize, IKEditError> {
    segment.parse().map_err(|_| IKEditError::StaleField)
}

/// The value a record field starts from, `None` for a field that may be absent.
fn field_default(spec: Spec) -> Option<GraphValue> {
    match spec {
        Spec::Bone => Some(GraphValue::U64(0)),
        Spec::Number(default) => Some(GraphValue::F64(default)),
        Spec::Integer(default, _) => Some(GraphValue::U64(default)),
        Spec::Toggle(default) => Some(GraphValue::Bool(default)),
        Spec::Choice(choices) => Some(GraphValue::String(choices[0].to_owned())),
        Spec::Vector => Some(GraphValue::Vec3([0.0; 3])),
        _ => None,
    }
}

fn set(value: &mut Option<GraphValue>, spec: Spec, rest: &[&str], text: &str) -> Result<(), IKEditError> {
    match (spec, rest) {
        (Spec::Bones | Spec::Chain | Spec::Numbers, [index]) => {
            let chain = matches!(spec, Spec::Chain);
            let index = index_of(index)?;
            let values = list_of(value, spec)?;
            if chain && index < 3 {
                // A leg reads all three bones at once, so choosing one holds the others' place.
                while values.len() < 3 {
                    values.push(GraphValue::U64(0));
                }
            }
            let slot = values.get_mut(index).ok_or(IKEditError::StaleField)?;
            let leaf = if matches!(spec, Spec::Numbers) {
                Spec::Number(1.0)
            } else {
                Spec::Bone
            };
            *slot = parse(leaf, text)?.ok_or(IKEditError::EmptyValue)?;
            Ok(())
        }
        (Spec::Records(record), [index, field, rest @ ..]) => {
            let index = index_of(index)?;
            let values = list_of(value, spec)?;
            let GraphValue::Map(map) = values.get_mut(index).ok_or(IKEditError::StaleField)? else {
                return Err(IKEditError::StaleField);
            };
            let field = record
                .fields
                .iter()
                .find(|item| item.key == *field)
                .ok_or(IKEditError::StaleField)?;
            let mut slot = map.values.get(field.key).cloned();
            set(&mut slot, field.spec, rest, text)?;
            // Lowering needs every value field present; a cleared one starts over.
            match slot.or_else(|| field_default(field.spec)) {
                Some(slot) => map.values.insert(field.key.to_owned(), slot),
                None => map.values.remove(field.key),
            };
            Ok(())
        }
        (Spec::Limit, []) => {
            if !LIMITS.contains(&text) {
                return Err(IKEditError::UnknownLimit(text.to_owned()));
            }
            if text == "free" {
                *value = None;
                return Ok(());
            }
            let map = limit_map(value)?;
            map.insert("kind".to_owned(), GraphValue::String(text.to_owned()));
            if text == "limited" {
                map.entry("min".to_owned())
                    .or_insert(GraphValue::F64(-std::f64::consts::FRAC_PI_4));
                map.entry("max".to_owned())
                    .or_insert(GraphValue::F64(std::f64::consts::FRAC_PI_4));
            }
            Ok(())
        }
        (Spec::Limit, [part @ ("min" | "max")]) => {
            let parsed = parse(Spec::Number(0.0), text)?.ok_or(IKEditError::EmptyValue)?;
            limit_map(value)?.insert((*part).to_owned(), parsed);
            Ok(())
        }
        (_, []) => {
            *value = parse(spec, text)?;
            Ok(())
        }
        _ => Err(IKEditError::StaleField),
    }
}

fn limit_map(
    value: &mut Option<GraphValue>,
) -> Result<&mut std::collections::BTreeMap<String, GraphValue>, IKEditError> {
    let value = value.get_or_insert_with(|| {
        GraphValue::Map(GraphMapValue {
            value_type: descriptor(Keys::TYPE_FLOAT).expect("static animation type"),
            values: Default::default(),
        })
    });
    match value {
        GraphValue::Map(map) => Ok(&mut map.values),
        _ => Err(IKEditError::StaleField),
    }
}

/// `text` as a value of a leaf field; `None` for an empty text.
fn parse(spec: Spec, text: &str) -> Result<Option<GraphValue>, IKEditError> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let number = |text: &str| {
        text.trim()
            .parse::<f64>()
            .ok()
            .filter(|value| (*value as f32).is_finite())
            .ok_or_else(|| IKEditError::InvalidNumber(text.trim().to_owned()))
    };
    let integer = |max: u64| {
        text.parse::<u64>()
            .ok()
            .filter(|value| *value <= max)
            .ok_or(IKEditError::InvalidInteger { max })
    };
    let value = match spec {
        Spec::Bone => GraphValue::U64(integer(U16_MAX)?),
        Spec::Variable(_) | Spec::OptionalVariable(_) => {
            GraphValue::Variable(text.parse::<VariableId>().map_err(|_| IKEditError::InvalidVariable)?)
        }
        Spec::Number(_) => GraphValue::F64(number(text)?),
        Spec::Integer(_, max) => GraphValue::U64(integer(max)?),
        Spec::Toggle(_) => GraphValue::Bool(text == "true"),
        Spec::Choice(choices) if choices.contains(&text) => GraphValue::String(text.to_owned()),
        Spec::Choice(choices) => {
            return Err(IKEditError::InvalidChoice(choices));
        }
        Spec::Vector => {
            let parts: Vec<&str> = text.split([',', ' ']).filter(|part| !part.is_empty()).collect();
            let [x, y, z] = parts.as_slice() else {
                return Err(IKEditError::InvalidVector);
            };
            GraphValue::Vec3([number(x)?, number(y)?, number(z)?])
        }
        _ => return Err(IKEditError::StaleField),
    };
    Ok(Some(value))
}

fn add(value: &mut Option<GraphValue>, spec: Spec, rest: &[&str]) -> Result<(), IKEditError> {
    if !rest.is_empty() {
        return Err(IKEditError::StaleField);
    }
    let values = list_of(value, spec)?;
    let item = match spec {
        // A chain usually runs down the skeleton in order.
        Spec::Bones => match values.last() {
            Some(GraphValue::U64(bone)) => GraphValue::U64(bone.saturating_add(1)),
            _ => GraphValue::U64(0),
        },
        Spec::Numbers => GraphValue::F64(1.0),
        Spec::Records(record) => GraphValue::Map(GraphMapValue {
            value_type: descriptor(record.element_type).expect("static animation type"),
            values: record
                .fields
                .iter()
                .filter_map(|field| Some((field.key.to_owned(), field_default(field.spec)?)))
                .collect(),
        }),
        _ => return Err(IKEditError::StaleField),
    };
    values.push(item);
    Ok(())
}

fn remove(value: &mut Option<GraphValue>, spec: Spec, rest: &[&str]) -> Result<(), IKEditError> {
    let [index] = rest else {
        return Err(IKEditError::StaleField);
    };
    if !matches!(spec, Spec::Bones | Spec::Numbers | Spec::Records(_)) {
        return Err(IKEditError::StaleField);
    }
    let index = index_of(index)?;
    let values = list_of(value, spec)?;
    if index >= values.len() {
        return Err(IKEditError::StaleField);
    }
    values.remove(index);
    Ok(())
}
