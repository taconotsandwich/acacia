//! Reading an input asset and the layout files its paths name.

use std::collections::{BTreeMap, BTreeSet};

/// The built-in layouts, the files acacia-input ships.
const BUILTIN_LAYOUTS: [&str; 8] = [
    include_str!("../../acacia-input/layouts/Keyboard.acaciadata"),
    include_str!("../../acacia-input/layouts/Mouse.acaciadata"),
    include_str!("../../acacia-input/layouts/Gamepad.acaciadata"),
    include_str!("../../acacia-input/layouts/TouchScreen.acaciadata"),
    include_str!("../../acacia-input/layouts/Pen.acaciadata"),
    include_str!("../../acacia-input/layouts/Gyroscope.acaciadata"),
    include_str!("../../acacia-input/layouts/Accelerometer.acaciadata"),
    include_str!("../../acacia-input/layouts/AttitudeSensor.acaciadata"),
];

/// What an action's handle reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ValueKind {
    Button,
    Axis,
    Vector2,
    /// A typed value with no Rust type of its own: Vector3, Quaternion,
    /// Pose or a custom value type.
    Other,
    /// An untyped pass-through action.
    Untyped,
}

pub(crate) struct Action {
    pub(crate) name: String,
    pub(crate) id: u64,
    pub(crate) value: ValueKind,
    /// The declared value type: its kind as `InputValueKind::ffi_kind`
    /// numbers it, and its name as C# names it.
    pub(crate) value_type: (u8, String),
}

pub(crate) struct Map {
    pub(crate) name: String,
    pub(crate) id: u64,
    pub(crate) actions: Vec<Action>,
}

/// The controls each layout declares itself, by layout name.
pub(crate) struct Layouts(BTreeMap<String, BTreeSet<String>>);

impl Layouts {
    pub(crate) fn builtin() -> Self {
        let mut layouts = Self(BTreeMap::new());
        for source in BUILTIN_LAYOUTS {
            layouts.add(source).expect("built-in layout files are valid");
        }
        layouts
    }

    /// Adds one layout file.
    pub(crate) fn add(&mut self, source: &str) -> Result<(), String> {
        let file: toml::Table = source.parse().map_err(|error| format!("not a layout file: {error}"))?;
        if file.get("type").and_then(toml::Value::as_str) != Some("acacia.input.inputdevicelayout") {
            return Err("expected type = \"acacia.input.inputdevicelayout\"".into());
        }
        let name = file
            .get("name")
            .and_then(toml::Value::as_str)
            .ok_or("a layout file needs a name")?;
        let mut controls = BTreeSet::new();
        for control in file
            .get("controls")
            .and_then(toml::Value::as_array)
            .into_iter()
            .flatten()
        {
            let control = control
                .get("name")
                .and_then(toml::Value::as_str)
                .ok_or_else(|| format!("a control of layout {name} has no name"))?;
            controls.insert(control.to_owned());
        }
        if self.0.insert(name.to_owned(), controls).is_some() {
            return Err(format!("layout {name} is declared twice"));
        }
        Ok(())
    }

    /// Whether `path` is `Layout/control` for a control that layout
    /// declares. Inherited controls are named by the layout that declares
    /// them, as at run time.
    fn declares(&self, path: &str) -> bool {
        path.split_once('/')
            .is_some_and(|(layout, control)| self.0.get(layout).is_some_and(|controls| controls.contains(control)))
    }
}

/// Reads an asset's maps, with the ids the runtime gives them, and checks
/// every binding path and composite part against `layouts`.
pub(crate) fn read_maps(source: &str, layouts: &Layouts) -> Result<Vec<Map>, String> {
    let root: toml::Table = source
        .parse()
        .map_err(|error| format!("the input asset is not TOML: {error}"))?;
    let Some(maps) = root.get("maps") else {
        return Ok(Vec::new());
    };
    let maps = maps.as_table().ok_or("`maps` is not a table")?;
    let mut read = Vec::new();
    for (name, map) in maps {
        let map = map.as_table().ok_or_else(|| format!("map {name} is not a table"))?;
        let key = text(map, "id", name)?.unwrap_or(name);
        let mut actions = Vec::new();
        for (action_name, action) in field(map, "actions", name, toml::Value::as_table)?
            .into_iter()
            .flatten()
        {
            let label = format!("{name}/{action_name}");
            let action = action
                .as_table()
                .ok_or_else(|| format!("action {label} is not a table"))?;
            check_paths(action, &label, layouts)?;
            let action_key = text(action, "id", &label)?
                .map(str::to_owned)
                .unwrap_or_else(|| format!("{key}/{action_name}"));
            actions.push(Action {
                name: action_name.clone(),
                id: id(&action_key)?,
                value: value_kind(action, &label)?,
                value_type: value_type(action, &label)?,
            });
        }
        read.push(Map {
            name: name.clone(),
            id: id(key)?,
            actions,
        });
    }
    Ok(read)
}

/// A field of the shape `as_shape` reads, when present.
fn field<'a, T: ?Sized>(
    table: &'a toml::Table,
    name: &str,
    owner: &str,
    as_shape: fn(&'a toml::Value) -> Option<&'a T>,
) -> Result<Option<&'a T>, String> {
    table
        .get(name)
        .map(|value| as_shape(value).ok_or_else(|| format!("`{name}` of {owner} has the wrong type")))
        .transpose()
}

/// A string field, when present.
fn text<'a>(table: &'a toml::Table, name: &str, owner: &str) -> Result<Option<&'a str>, String> {
    field(table, name, owner, toml::Value::as_str)
}

/// The xxh64 of an identity key, as `ActionId::from_key` and
/// `MapId::from_key` compute it.
fn id(key: &str) -> Result<u64, String> {
    let id = xxhash_rust::xxh64::xxh64(key.as_bytes(), 0);
    if key.is_empty() || id == 0 {
        return Err(format!(
            "input identity key must be nonempty and hash to a nonzero id: {key}"
        ));
    }
    Ok(id)
}

/// The action's value kind: its `value` type when set, else its `type`'s.
fn value_kind(action: &toml::Table, label: &str) -> Result<ValueKind, String> {
    let kind = match text(action, "type", label)? {
        Some("Button") => ValueKind::Button,
        Some("Axis") => ValueKind::Axis,
        Some("Vector2") => ValueKind::Vector2,
        Some("PassThrough") => ValueKind::Untyped,
        Some(other) => return Err(format!("action {label} has an unknown type {other}")),
        None => return Err(format!("action {label} has no type")),
    };
    Ok(match text(action, "value", label)? {
        None => kind,
        Some("None" | "InputValue") => ValueKind::Untyped,
        Some("Button") => ValueKind::Button,
        Some("Axis") => ValueKind::Axis,
        Some("Vector2") => ValueKind::Vector2,
        Some(_) => ValueKind::Other,
    })
}

/// The action's declared value type: its `value` when set, else its
/// `type`'s. An untyped action's is `Value`, as C# names it.
fn value_type(action: &toml::Table, label: &str) -> Result<(u8, String), String> {
    let declared = match text(action, "value", label)? {
        Some(value) => value,
        None => match text(action, "type", label)? {
            Some("PassThrough") | None => "InputValue",
            Some(kind) => kind,
        },
    };
    let kind = match declared {
        "None" | "InputValue" => return Ok((0, "Value".to_owned())),
        "Button" => 1,
        "Axis" => 2,
        "Vector2" => 3,
        "Vector3" => 4,
        "Quaternion" => 5,
        "Pose" => 6,
        _ => 255,
    };
    Ok((kind, declared.to_owned()))
}

/// Every binding path and composite part names a declared control.
fn check_paths(action: &toml::Table, label: &str, layouts: &Layouts) -> Result<(), String> {
    let bindings = field(action, "bindings", label, toml::Value::as_array)?;
    for binding in bindings.into_iter().flatten() {
        let owner = format!("a binding of {label}");
        let binding = binding.as_table().ok_or_else(|| format!("{owner} is not a table"))?;
        let mut paths = Vec::from_iter(text(binding, "path", &owner)?);
        for part in field(binding, "parts", &owner, toml::Value::as_table)?
            .into_iter()
            .flat_map(|parts| parts.values())
        {
            paths.push(
                part.as_str()
                    .ok_or_else(|| format!("a part of {owner} is not a path"))?,
            );
        }
        for path in paths {
            if !layouts.declares(path) {
                return Err(format!("`{path}` in {label} names no control a layout file declares"));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/asset.rs"]
mod tests;
