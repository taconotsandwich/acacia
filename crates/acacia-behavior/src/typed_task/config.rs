//! A typed task node's authored configuration: the bytes the graph carries,
//! decoded by the rules the managed `BehaviorTaskConfig` reads them with, the
//! fields a task type declares, and the reader its decode function asks.

use acacia_core::{Asset, AssetId, AssetRef};

use super::{AssetTypeLookup, BehaviorBindingProblem, BehaviorBindingProblemKind};

/// The kind of a configuration field, by the managed `BehaviorTaskFieldKind` name.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum FieldKind {
    Bool,
    Int,
    Float,
    String,
    Choice,
    AssetRef,
    Identifier,
}

/// One configuration value, by the kind the format gives it.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum ConfigValue {
    Bool(bool),
    Int(i32),
    Float(f32),
    String(String),
    Choice(String),
    AssetRef(AssetId),
    Identifier(u32),
}

impl ConfigValue {
    fn kind(&self) -> FieldKind {
        match self {
            Self::Bool(_) => FieldKind::Bool,
            Self::Int(_) => FieldKind::Int,
            Self::Float(_) => FieldKind::Float,
            Self::String(_) => FieldKind::String,
            Self::Choice(_) => FieldKind::Choice,
            Self::AssetRef(_) => FieldKind::AssetRef,
            Self::Identifier(_) => FieldKind::Identifier,
        }
    }
}

/// A node's configuration: its fields in strictly ascending byte order.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct TaskConfig {
    values: Vec<(String, ConfigValue)>,
}

impl TaskConfig {
    /// The configuration `bytes` encode, or `None` when they break the format.
    pub(crate) fn decode(bytes: &[u8]) -> Option<Self> {
        let mut reader = Bytes(bytes);
        let count = reader.u32()?;
        if count as usize > bytes.len() {
            return None;
        }
        let mut values: Vec<(String, ConfigValue)> = Vec::with_capacity(count as usize);
        for _ in 0..count {
            let name = reader.text()?;
            if name.trim().is_empty()
                || values
                    .last()
                    .is_some_and(|(previous, _)| previous.as_bytes() >= name.as_bytes())
            {
                return None;
            }
            let value = match reader.u8()? {
                1 => match reader.u8()? {
                    0 => ConfigValue::Bool(false),
                    1 => ConfigValue::Bool(true),
                    _ => return None,
                },
                2 => ConfigValue::Int(i32::from_le_bytes(reader.array()?)),
                3 => ConfigValue::Float(f32::from_le_bytes(reader.array()?)),
                4 => ConfigValue::String(reader.text()?),
                5 => ConfigValue::Choice(reader.text()?),
                6 => ConfigValue::AssetRef(AssetId::from_uuid(uuid::Uuid::from_bytes(reader.array()?))),
                7 => ConfigValue::Identifier(u32::from_le_bytes(reader.array()?)),
                _ => return None,
            };
            values.push((name, value));
        }
        reader.0.is_empty().then_some(Self { values })
    }

    fn get(&self, name: &str) -> Option<&ConfigValue> {
        self.values
            .iter()
            .find_map(|(field, value)| (field == name).then_some(value))
    }

    pub(super) fn names(&self) -> impl Iterator<Item = &str> {
        self.values.iter().map(|(name, _)| name.as_str())
    }
}

struct Bytes<'a>(&'a [u8]);

impl Bytes<'_> {
    fn array<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (head, rest) = self.0.split_first_chunk::<N>()?;
        self.0 = rest;
        Some(*head)
    }

    fn u8(&mut self) -> Option<u8> {
        self.array::<1>().map(|[byte]| byte)
    }

    fn u32(&mut self) -> Option<u32> {
        self.array().map(u32::from_le_bytes)
    }

    fn text(&mut self) -> Option<String> {
        let length = self.u32()? as usize;
        if length > self.0.len() {
            return None;
        }
        let (text, rest) = self.0.split_at(length);
        self.0 = rest;
        String::from_utf8(text.to_vec()).ok()
    }
}

/// One configuration field a task type declares: its name, kind, whether a
/// node must set it, and the value it reads as when an optional field is unset.
#[derive(Clone, Debug)]
pub struct BehaviorTaskField {
    name: String,
    kind: FieldKind,
    required: bool,
    default: Option<ConfigValue>,
    members: Vec<String>,
    asset_type: &'static str,
}

impl BehaviorTaskField {
    fn new(name: &str, kind: FieldKind, required: bool, default: Option<ConfigValue>) -> Self {
        assert!(!name.trim().is_empty(), "a task field needs a name");
        Self {
            name: name.to_string(),
            kind,
            required,
            default,
            members: Vec::new(),
            asset_type: "",
        }
    }

    /// Declares a `bool` field.
    pub fn bool(name: &str, required: bool, default: bool) -> Self {
        Self::new(name, FieldKind::Bool, required, Some(ConfigValue::Bool(default)))
    }

    /// Declares an `int` field.
    pub fn int(name: &str, required: bool, default: i32) -> Self {
        Self::new(name, FieldKind::Int, required, Some(ConfigValue::Int(default)))
    }

    /// Declares a `float` field.
    pub fn float(name: &str, required: bool, default: f32) -> Self {
        Self::new(name, FieldKind::Float, required, Some(ConfigValue::Float(default)))
    }

    /// Declares a text field; an optional one without a default reads as `None`.
    pub fn string(name: &str, required: bool, default: Option<&str>) -> Self {
        let default = default.map(|text| ConfigValue::String(text.to_string()));
        Self::new(name, FieldKind::String, required, default)
    }

    /// Declares a choice field by its member names.
    pub fn choice(name: &str, required: bool, members: &[&str], default: Option<&str>) -> Self {
        let default = default.map(|member| ConfigValue::Choice(member.to_string()));
        let mut field = Self::new(name, FieldKind::Choice, required, default);
        field.members = members.iter().map(|member| member.to_string()).collect();
        field
    }

    /// Declares a reference to a `T` asset. An optional field reads as the nil
    /// reference when the node has none.
    pub fn asset_ref<T: Asset>(name: &str, required: bool) -> Self {
        let mut field = Self::new(name, FieldKind::AssetRef, required, None);
        field.asset_type = T::TYPE_NAME;
        field
    }

    /// Declares a typed identifier field.
    pub fn identifier(name: &str, required: bool, default: u32) -> Self {
        Self::new(
            name,
            FieldKind::Identifier,
            required,
            Some(ConfigValue::Identifier(default)),
        )
    }

    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    /// Adds every problem the node `leaf` configures this field with.
    pub(super) fn validate(
        &self,
        leaf: &str,
        config: &TaskConfig,
        asset_type: AssetTypeLookup<'_>,
        problems: &mut Vec<BehaviorBindingProblem>,
    ) {
        let problem = |kind, detail: String| {
            let message = format!("Task type '{leaf}' field '{}' {detail}", self.name);
            BehaviorBindingProblem::new(kind, leaf, Some(&self.name), message)
        };
        let Some(value) = config.get(&self.name) else {
            if self.required {
                problems.push(problem(
                    BehaviorBindingProblemKind::MissingRequiredValue,
                    "has no value.".into(),
                ));
            }
            return;
        };
        match value {
            _ if value.kind() != self.kind => problems.push(problem(
                BehaviorBindingProblemKind::IncompatibleValue,
                format!("expects {:?} but the graph carries {:?}.", self.kind, value.kind()),
            )),
            ConfigValue::Choice(member) if !self.members.contains(member) => problems.push(problem(
                BehaviorBindingProblemKind::IncompatibleValue,
                format!("has no member '{member}'."),
            )),
            ConfigValue::AssetRef(asset) if *asset == AssetId::NIL => {
                if self.required {
                    let detail = "has an empty asset reference.".into();
                    problems.push(problem(BehaviorBindingProblemKind::MissingRequiredValue, detail));
                }
            }
            ConfigValue::AssetRef(asset) => {
                let reason = match asset_type(*asset) {
                    Ok(type_name) if type_name == self.asset_type => return,
                    Ok(_) => String::from("."),
                    Err(error) => format!(": {error}"),
                };
                problems.push(problem(
                    BehaviorBindingProblemKind::UnresolvedAsset,
                    format!("references asset '{asset}', which does not resolve to the field's type{reason}"),
                ));
            }
            _ => {}
        }
    }
}

/// A field in the terms of the task manifest, which the editor's catalog
/// reads engine task types through as it reads the managed ones.
#[cfg(feature = "graph-authoring")]
impl BehaviorTaskField {
    /// The kind, by the manifest's name for it.
    pub(crate) fn manifest_kind(&self) -> &'static str {
        match self.kind {
            FieldKind::Bool => "bool",
            FieldKind::Int => "int",
            FieldKind::Float => "float",
            FieldKind::String => "string",
            FieldKind::Choice => "choice",
            FieldKind::AssetRef => "assetRef",
            FieldKind::Identifier => "identifier",
        }
    }

    /// The value a new node starts with, as manifest JSON. A required field
    /// has none: a node must set it.
    pub(crate) fn manifest_default(&self) -> Option<serde_json::Value> {
        if self.required {
            return None;
        }
        Some(match self.default.as_ref()? {
            ConfigValue::Bool(value) => (*value).into(),
            ConfigValue::Int(value) => (*value).into(),
            // The shortest decimal that reads back as the `f32`, so a default
            // of 0.1 starts as 0.1 rather than its widened bits.
            ConfigValue::Float(value) => acacia_binary::f32_to_decimal_f64(*value).into(),
            ConfigValue::String(text) | ConfigValue::Choice(text) => text.clone().into(),
            ConfigValue::AssetRef(_) => return None,
            ConfigValue::Identifier(value) => (*value).into(),
        })
    }

    pub(crate) fn required(&self) -> bool {
        self.required
    }

    pub(crate) fn members(&self) -> &[String] {
        &self.members
    }

    /// The catalog type an asset field references; `None` for other kinds.
    pub(crate) fn asset_type(&self) -> Option<&'static str> {
        (self.kind == FieldKind::AssetRef).then_some(self.asset_type)
    }
}

/// The configuration of the node a task type binds to, for the type's decode
/// function. The binding checked every value against the type's fields first,
/// so a read names a declared field and gets its kind.
pub struct BehaviorTaskConfigReader<'a> {
    config: &'a TaskConfig,
    fields: &'a [BehaviorTaskField],
}

impl<'a> BehaviorTaskConfigReader<'a> {
    pub(crate) fn new(config: &'a TaskConfig, fields: &'a [BehaviorTaskField]) -> Self {
        Self { config, fields }
    }

    /// Reads a `bool` field.
    pub fn bool(&self, name: &str) -> bool {
        match self.require(name) {
            ConfigValue::Bool(value) => *value,
            other => wrong_kind(name, FieldKind::Bool, other),
        }
    }

    /// Reads an `int` field.
    pub fn int(&self, name: &str) -> i32 {
        match self.require(name) {
            ConfigValue::Int(value) => *value,
            other => wrong_kind(name, FieldKind::Int, other),
        }
    }

    /// Reads a `float` field.
    pub fn float(&self, name: &str) -> f32 {
        match self.require(name) {
            ConfigValue::Float(value) => *value,
            other => wrong_kind(name, FieldKind::Float, other),
        }
    }

    /// Reads a text field; `None` only when the field is optional and has no default.
    pub fn string(&self, name: &str) -> Option<String> {
        match self.find(name)? {
            ConfigValue::String(value) => Some(value.clone()),
            other => wrong_kind(name, FieldKind::String, other),
        }
    }

    /// Reads a choice field's member name.
    pub fn enum_name(&self, name: &str) -> String {
        match self.require(name) {
            ConfigValue::Choice(member) => member.clone(),
            other => wrong_kind(name, FieldKind::Choice, other),
        }
    }

    /// Reads an asset reference field; nil only when the field is optional and has no value.
    pub fn asset_ref<T: Asset>(&self, name: &str) -> AssetRef<T> {
        match self.find(name) {
            Some(ConfigValue::AssetRef(asset)) => AssetRef::new(*asset),
            Some(other) => wrong_kind(name, FieldKind::AssetRef, other),
            None => AssetRef::nil(),
        }
    }

    /// Reads a typed identifier field.
    pub fn identifier(&self, name: &str) -> u32 {
        match self.require(name) {
            ConfigValue::Identifier(value) => *value,
            other => wrong_kind(name, FieldKind::Identifier, other),
        }
    }

    fn require(&self, name: &str) -> &ConfigValue {
        self.find(name)
            .unwrap_or_else(|| panic!("Task configuration field '{name}' has no value."))
    }

    fn find(&self, name: &str) -> Option<&ConfigValue> {
        if let Some(value) = self.config.get(name) {
            return Some(value);
        }
        match self.fields.iter().find(|field| field.name == name) {
            Some(field) => field.default.as_ref(),
            None => panic!("Task type declares no configuration field '{name}'."),
        }
    }
}

/// A read of a field as another kind than it declares: a fault in the decode function.
fn wrong_kind(name: &str, expected: FieldKind, value: &ConfigValue) -> ! {
    panic!(
        "Task configuration field '{name}' is read as {expected:?} but holds {:?}.",
        value.kind()
    )
}
