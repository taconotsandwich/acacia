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

/// Set the leaf at `segs` within a component's TOML table to `leaf`. `segs[0]`
/// keys into `table`; deeper segments traverse existing nested tables/arrays
/// (intermediate containers must already exist). Returns a human-readable error
/// on a type/shape mismatch.
pub(super) fn set_field_path_value(
    table: &mut toml::Table,
    segs: &[FieldPathSeg],
    leaf: toml::Value,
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
    value: &mut toml::Value,
    segs: &[FieldPathSeg],
    leaf: toml::Value,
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
pub(super) fn default_toml_for_type(ty: &FieldType) -> toml::Value {
    match ty {
        FieldType::Bool => toml::Value::Boolean(false),
        FieldType::I32 | FieldType::I64 | FieldType::U32 | FieldType::U64 => {
            toml::Value::Integer(0)
        }
        FieldType::F32 | FieldType::F64 => toml::Value::Float(0.0),
        FieldType::String
        | FieldType::AssetRef { .. }
        | FieldType::EntityRef
        | FieldType::ComponentRef { .. } => toml::Value::String(String::new()),
        FieldType::Reference { .. } => toml::Value::Integer(0),
        FieldType::Enum { variants } => {
            toml::Value::String(variants.first().cloned().unwrap_or_default())
        }
        FieldType::Vec2 => toml::Value::Array(vec![toml::Value::Float(0.0); 2]),
        FieldType::Vec3 => toml::Value::Array(vec![toml::Value::Float(0.0); 3]),
        FieldType::Vec4 | FieldType::Quat | FieldType::Color => {
            toml::Value::Array(vec![toml::Value::Float(0.0); 4])
        }
        FieldType::Table { fields } => {
            let mut table = toml::Table::new();
            for field in fields {
                table.insert(field.name.clone(), default_toml_for_type(&field.ty));
            }
            toml::Value::Table(table)
        }
        FieldType::Array { .. } => toml::Value::Array(Vec::new()),
        FieldType::Bytes | FieldType::Custom { .. } => toml::Value::String(String::new()),
    }
}

/// Resolve a mutable reference to the TOML value at `segs` (relative to a value).
fn value_at_path_mut<'a>(
    value: &'a mut toml::Value,
    segs: &[FieldPathSeg],
) -> Result<&'a mut toml::Value, String> {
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
    table: &'a mut toml::Table,
    segs: &[FieldPathSeg],
) -> Result<&'a mut Vec<toml::Value>, String> {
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
