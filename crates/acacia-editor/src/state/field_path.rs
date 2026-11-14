use acacia_api_desc::FieldType;

/// One segment of a component field path: a named struct field or an array
/// index. Lets the inspector address values nested inside `Table`/`Array`
/// fields (e.g. `waypoints[2].speed`).
#[derive(Debug, Clone, PartialEq)]
pub(super) enum FieldPathSeg {
    Key(String),
    Index(usize),
}

/// Parse a component field path such as `waypoints[2].speed` into segments. A
/// bare leading name is the component field (key); `[n]` indexes an array; `.x`
/// descends into a nested struct field. Returns `None` on malformed syntax or a
/// path that does not begin with a field name.
pub(super) fn parse_field_path(path: &str) -> Option<Vec<FieldPathSeg>> {
    let bytes = path.as_bytes();
    let n = bytes.len();
    let mut segs = Vec::new();
    let mut i = 0;
    let mut expect_key = true;
    while i < n {
        match bytes[i] {
            b'[' => {
                let start = i + 1;
                let mut j = start;
                while j < n && bytes[j] != b']' {
                    j += 1;
                }
                if j >= n {
                    return None;
                }
                let idx: usize = path.get(start..j)?.trim().parse().ok()?;
                segs.push(FieldPathSeg::Index(idx));
                i = j + 1;
                expect_key = false;
            }
            b'.' => {
                if expect_key {
                    return None;
                }
                i += 1;
                expect_key = true;
            }
            _ => {
                let start = i;
                while i < n && bytes[i] != b'.' && bytes[i] != b'[' {
                    i += 1;
                }
                if i == start {
                    return None;
                }
                segs.push(FieldPathSeg::Key(path[start..i].to_string()));
                expect_key = false;
            }
        }
    }
    // A dangling `expect_key` means an empty path or a trailing '.' (e.g. `a.`).
    if expect_key {
        return None;
    }
    match segs.first() {
        Some(FieldPathSeg::Key(_)) => Some(segs),
        _ => None,
    }
}

/// Render `segments` in the syntax [`parse_field_path`] reads.
pub(super) fn format_field_path(segments: &[FieldPathSeg]) -> String {
    let mut path = String::new();
    for segment in segments {
        match segment {
            FieldPathSeg::Key(key) => {
                if !path.is_empty() {
                    path.push('.');
                }
                path.push_str(key);
            }
            FieldPathSeg::Index(index) => path.push_str(&format!("[{index}]")),
        }
    }
    path
}

/// Walk a field's declared [`FieldType`] alongside the trailing path segments to
/// find the leaf value's type, so nested edits parse against the right type.
/// `None` if the path does not match the type's shape.
pub(super) fn resolve_leaf_type<'a>(
    mut ty: &'a FieldType,
    segs: &[FieldPathSeg],
) -> Option<&'a FieldType> {
    for seg in segs {
        match (seg, ty) {
            (FieldPathSeg::Key(key), FieldType::Table { fields }) => {
                ty = &fields.iter().find(|field| &field.name == key)?.ty;
            }
            (FieldPathSeg::Index(_), FieldType::Array { element }) => {
                ty = element;
            }
            _ => return None,
        }
    }
    Some(ty)
}

pub(super) fn field_path_value<'a>(
    table: &'a acacia_binary::Table,
    segments: &[FieldPathSeg],
) -> Option<&'a acacia_binary::Value> {
    let FieldPathSeg::Key(root) = segments.first()? else {
        return None;
    };
    let mut value = table.get(root)?;
    for segment in &segments[1..] {
        value = match segment {
            FieldPathSeg::Key(key) => value.as_table()?.get(key)?,
            FieldPathSeg::Index(index) => value.as_array()?.get(*index)?,
        };
    }
    Some(value)
}

/// Set the leaf at `segs` within a component's TOML table to `leaf`. `segs[0]`
/// keys into `table`; deeper segments traverse existing nested tables/arrays
/// (intermediate containers must already exist). Returns a human-readable error
/// on a type/shape mismatch.
pub(super) fn set_field_path_value(
    table: &mut acacia_binary::Table,
    segs: &[FieldPathSeg],
    leaf: acacia_binary::Value,
) -> Result<(), String> {
    let FieldPathSeg::Key(top) = &segs[0] else {
        return Err("path must start with a field name".to_string());
    };
    if segs.len() == 1 {
        table.insert(top.clone(), leaf);
        return Ok(());
    }
    let entry = table
        .get_mut(top)
        .ok_or_else(|| format!("field '{top}' is not set on this node yet"))?;
    set_value_path(entry, &segs[1..], leaf)
}

fn set_value_path(
    value: &mut acacia_binary::Value,
    segs: &[FieldPathSeg],
    leaf: acacia_binary::Value,
) -> Result<(), String> {
    match segs.split_first() {
        None => {
            *value = leaf;
            Ok(())
        }
        Some((FieldPathSeg::Key(key), rest)) => {
            let table = value
                .as_table_mut()
                .ok_or_else(|| format!("expected a table at '{key}'"))?;
            let entry = table
                .get_mut(key)
                .ok_or_else(|| format!("missing key '{key}' in path"))?;
            set_value_path(entry, rest, leaf)
        }
        Some((FieldPathSeg::Index(idx), rest)) => {
            let array = value
                .as_array_mut()
                .ok_or_else(|| format!("expected an array at index {idx}"))?;
            let entry = array
                .get_mut(*idx)
                .ok_or_else(|| format!("array index {idx} is out of bounds"))?;
            set_value_path(entry, rest, leaf)
        }
    }
}

/// An in-place edit to an array field inside a component (inspector array UI).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComponentArrayOp {
    /// Append a default-valued element.
    Insert,
    /// Remove the element at this index.
    Remove(usize),
    /// Move the element from one index to another.
    Move { from: usize, to: usize },
}

/// Build a default TOML value for a field type, used when appending a new array
/// element in the inspector.
pub(super) fn default_value_for_type(ty: &FieldType) -> acacia_binary::Value {
    match ty {
        FieldType::Bool => acacia_binary::Value::Boolean(false),
        FieldType::I32 | FieldType::I64 | FieldType::U32 | FieldType::U64 => {
            acacia_binary::Value::Integer(0)
        }
        FieldType::F32 | FieldType::F64 => acacia_binary::Value::Float(0.0),
        FieldType::String
        | FieldType::AssetRef { .. }
        | FieldType::EntityRef
        | FieldType::ComponentRef { .. } => acacia_binary::Value::String(String::new()),
        FieldType::Reference { .. } => acacia_binary::Value::Integer(0),
        FieldType::Enum { variants } => {
            acacia_binary::Value::String(variants.first().cloned().unwrap_or_default())
        }
        FieldType::Vec2 => acacia_binary::Value::Array(vec![acacia_binary::Value::Float(0.0); 2]),
        FieldType::Vec3 => acacia_binary::Value::Array(vec![acacia_binary::Value::Float(0.0); 3]),
        FieldType::Vec4 | FieldType::Quat | FieldType::Color => {
            acacia_binary::Value::Array(vec![acacia_binary::Value::Float(0.0); 4])
        }
        FieldType::Table { fields } => {
            let mut table = acacia_binary::Table::new();
            for field in fields {
                table.insert(field.name.clone(), default_value_for_type(&field.ty));
            }
            acacia_binary::Value::Table(table)
        }
        FieldType::Array { .. } => acacia_binary::Value::Array(Vec::new()),
        FieldType::Bytes | FieldType::Custom { .. } => acacia_binary::Value::String(String::new()),
    }
}

/// Resolve a mutable reference to the TOML value at `segs` (relative to a value).
fn value_at_path_mut<'a>(
    value: &'a mut acacia_binary::Value,
    segs: &[FieldPathSeg],
) -> Result<&'a mut acacia_binary::Value, String> {
    match segs.split_first() {
        None => Ok(value),
        Some((FieldPathSeg::Key(key), rest)) => {
            let entry = value
                .as_table_mut()
                .ok_or_else(|| format!("expected a table at '{key}'"))?
                .get_mut(key)
                .ok_or_else(|| format!("missing key '{key}' in path"))?;
            value_at_path_mut(entry, rest)
        }
        Some((FieldPathSeg::Index(idx), rest)) => {
            let entry = value
                .as_array_mut()
                .ok_or_else(|| format!("expected an array at index {idx}"))?
                .get_mut(*idx)
                .ok_or_else(|| format!("array index {idx} is out of bounds"))?;
            value_at_path_mut(entry, rest)
        }
    }
}

/// Resolve a mutable reference to the TOML array a component field path points
/// to (`segs[0]` keys into the component table).
pub(super) fn array_at_path<'a>(
    table: &'a mut acacia_binary::Table,
    segs: &[FieldPathSeg],
) -> Result<&'a mut Vec<acacia_binary::Value>, String> {
    let FieldPathSeg::Key(top) = &segs[0] else {
        return Err("path must start with a field name".to_string());
    };
    let entry = table
        .get_mut(top)
        .ok_or_else(|| format!("field '{top}' is not set on this node yet"))?;
    let value = value_at_path_mut(entry, &segs[1..])?;
    value
        .as_array_mut()
        .ok_or_else(|| "field path does not point to an array".to_string())
}
