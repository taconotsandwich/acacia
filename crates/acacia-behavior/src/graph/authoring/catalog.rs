//! The typed tasks and method leaves a project's scripts declare, as the
//! weaver wrote them. Palettes and field rows come from here and nowhere else,
//! so the editor and the runtime never hold separate task definitions.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use acacia_core::AssetId;
use acacia_graph::{DescriptorRef, GraphAssetValue, GraphValue, descriptor};
use serde::Deserialize;

use super::keys::{BehaviorGraphDescriptorKeys as Keys, key_ref};

pub const BEHAVIOR_TASK_MANIFEST_FILE: &str = "behavior_task_manifest.json";

const MANIFEST_SCHEMA_VERSION: u32 = 1;

/// How the manifest load went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BehaviorTaskManifestStatus {
    Loaded,
    /// No manifest next to the build's other metadata: normal until the
    /// project's scripts have been built.
    Absent,
    /// A manifest exists but cannot be used. An empty catalog here would look
    /// like a project that declares no tasks, so the reason travels with it.
    Broken(PathBuf, String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct BehaviorTaskType {
    pub id: String,
    pub full_name: String,
    pub name: String,
    pub category: Option<String>,
    pub tooltip: Option<String>,
    pub fields: Vec<BehaviorTaskField>,
}

impl BehaviorTaskType {
    pub fn field(&self, name: &str) -> Option<&BehaviorTaskField> {
        self.fields.iter().find(|field| field.name == name)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct BehaviorTaskField {
    pub name: String,
    pub kind: BehaviorTaskFieldKind,
    pub required: bool,
    /// The value a new node starts with. A required field has none, and neither
    /// has an optional one the manifest defaults to null.
    pub default: Option<GraphValue>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BehaviorTaskFieldKind {
    Bool,
    Int,
    Float,
    String,
    Enum {
        enum_type: String,
        members: Vec<String>,
    },
    AssetRef {
        expected: DescriptorRef,
    },
    Identifier,
}

impl BehaviorTaskFieldKind {
    /// Whether a document value is one this field binds at runtime.
    pub fn accepts(&self, value: &GraphValue) -> bool {
        match (self, value) {
            (Self::Bool, GraphValue::Bool(_))
            | (Self::Int, GraphValue::I64(_))
            | (Self::Float, GraphValue::F64(_))
            | (Self::String, GraphValue::String(_))
            | (Self::AssetRef { .. }, GraphValue::Asset(_))
            | (Self::Identifier, GraphValue::U64(_)) => true,
            (Self::Enum { enum_type, members }, GraphValue::Enum(key)) => members
                .iter()
                .any(|member| key.as_str() == enum_choice_key(enum_type, member)),
            _ => false,
        }
    }
}

pub(super) fn enum_choice_key(enum_type: &str, member: &str) -> String {
    format!("{}{enum_type}.{member}", Keys::TASK_ENUM_PREFIX)
}

/// A method leaf a script declares, which a palette entry can name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BehaviorLeafEntry {
    pub owner: String,
    pub name: String,
    pub kind: String,
    pub category: Option<String>,
    pub tooltip: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BehaviorTaskCatalog {
    status: BehaviorTaskManifestStatus,
    tasks: Vec<BehaviorTaskType>,
    leaves: Vec<BehaviorLeafEntry>,
}

impl BehaviorTaskCatalog {
    /// The catalog of a project with no manifest to read.
    pub fn absent() -> Self {
        Self {
            status: BehaviorTaskManifestStatus::Absent,
            tasks: Vec::new(),
            leaves: Vec::new(),
        }
    }

    /// Read the manifest in a build's script output `directory`.
    pub fn load(directory: &Path) -> Self {
        let path = directory.join(BEHAVIOR_TASK_MANIFEST_FILE);
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Self::absent(),
            Err(error) => return Self::broken(path, error.to_string()),
        };
        match parse(&text) {
            Ok((tasks, leaves)) => Self {
                status: BehaviorTaskManifestStatus::Loaded,
                tasks,
                leaves,
            },
            Err(reason) => Self::broken(path, reason),
        }
    }

    fn broken(path: PathBuf, reason: String) -> Self {
        Self {
            status: BehaviorTaskManifestStatus::Broken(path, reason),
            tasks: Vec::new(),
            leaves: Vec::new(),
        }
    }

    pub fn status(&self) -> &BehaviorTaskManifestStatus {
        &self.status
    }

    pub fn tasks(&self) -> &[BehaviorTaskType] {
        &self.tasks
    }

    pub fn task(&self, id: &str) -> Option<&BehaviorTaskType> {
        self.tasks.iter().find(|task| task.id == id)
    }

    pub fn leaves(&self) -> &[BehaviorLeafEntry] {
        &self.leaves
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ManifestDocument {
    schema_version: u32,
    tasks: Vec<ManifestTask>,
    leaves: Vec<ManifestLeaf>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ManifestTask {
    id: String,
    full_name: String,
    name: String,
    category: Option<String>,
    tooltip: Option<String>,
    fields: Vec<ManifestField>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ManifestField {
    name: String,
    kind: String,
    required: bool,
    #[serde(default)]
    default: Option<serde_json::Value>,
    asset_type: Option<String>,
    enum_type: Option<String>,
    #[serde(default)]
    values: Vec<String>,
}

#[derive(Deserialize)]
struct ManifestLeaf {
    owner: String,
    name: String,
    kind: String,
    category: Option<String>,
    tooltip: Option<String>,
}

fn parse(text: &str) -> Result<(Vec<BehaviorTaskType>, Vec<BehaviorLeafEntry>), String> {
    let document: ManifestDocument =
        serde_json::from_str(text).map_err(|error| error.to_string())?;
    if document.schema_version != MANIFEST_SCHEMA_VERSION {
        return Err(format!(
            "schema version {} is not the supported {MANIFEST_SCHEMA_VERSION}",
            document.schema_version
        ));
    }
    let mut ids = HashSet::new();
    let mut tasks = Vec::with_capacity(document.tasks.len());
    for task in document.tasks {
        if !ids.insert(task.id.clone()) {
            return Err(format!("task type '{}' is declared twice", task.id));
        }
        tasks.push(parse_task(task)?);
    }
    let leaves = document
        .leaves
        .into_iter()
        .map(|leaf| BehaviorLeafEntry {
            owner: leaf.owner,
            name: leaf.name,
            kind: leaf.kind,
            category: leaf.category,
            tooltip: leaf.tooltip,
        })
        .collect();
    Ok((tasks, leaves))
}

/// A task is a node kind and its fields are properties, so an id or a name no
/// descriptor key can spell is a broken manifest rather than a missing row.
fn parse_task(task: ManifestTask) -> Result<BehaviorTaskType, String> {
    let id = task.id;
    descriptor(&format!("{}{id}", Keys::TASK_KIND_PREFIX))
        .map_err(|error| format!("task type '{id}' cannot be a node kind: {error}"))?;
    let mut fields = Vec::with_capacity(task.fields.len());
    for field in task.fields {
        fields.push(parse_field(field).map_err(|reason| format!("task type '{id}': {reason}"))?);
    }
    Ok(BehaviorTaskType {
        id,
        full_name: task.full_name,
        name: task.name,
        category: task.category,
        tooltip: task.tooltip,
        fields,
    })
}

fn parse_field(field: ManifestField) -> Result<BehaviorTaskField, String> {
    let name = field.name;
    descriptor(&format!("{}{name}", Keys::TASK_FIELD_PREFIX))
        .map_err(|error| format!("field '{name}' cannot be a property: {error}"))?;
    let kind = match field.kind.as_str() {
        "bool" => BehaviorTaskFieldKind::Bool,
        "int" => BehaviorTaskFieldKind::Int,
        "float" => BehaviorTaskFieldKind::Float,
        "string" => BehaviorTaskFieldKind::String,
        "identifier" => BehaviorTaskFieldKind::Identifier,
        "enum" => {
            let enum_type = field
                .enum_type
                .ok_or_else(|| format!("enum field '{name}' names no enum type"))?;
            for member in &field.values {
                descriptor(&enum_choice_key(&enum_type, member)).map_err(|error| {
                    format!("field '{name}' member '{member}' cannot be a choice: {error}")
                })?;
            }
            BehaviorTaskFieldKind::Enum {
                enum_type,
                members: field.values,
            }
        }
        "assetRef" => {
            let asset_type = field
                .asset_type
                .ok_or_else(|| format!("asset field '{name}' names no asset type"))?;
            // Assets register under their short type name, which pickers filter by.
            let short = asset_type.rsplit('.').next().unwrap_or(&asset_type);
            let expected = descriptor(short).map_err(|error| {
                format!("field '{name}' asset type '{asset_type}' is not usable: {error}")
            })?;
            BehaviorTaskFieldKind::AssetRef { expected }
        }
        other => return Err(format!("field '{name}' has the unknown kind '{other}'")),
    };
    if field.required && field.default.is_some() {
        return Err(format!("required field '{name}' declares a default"));
    }
    let default = match &field.default {
        Some(value) => Some(
            default_value(&kind, value)
                .ok_or_else(|| format!("field '{name}' declares the default {value}"))?,
        ),
        None => None,
    };
    Ok(BehaviorTaskField {
        name,
        kind,
        required: field.required,
        default,
    })
}

fn default_value(kind: &BehaviorTaskFieldKind, value: &serde_json::Value) -> Option<GraphValue> {
    match kind {
        BehaviorTaskFieldKind::Bool => value.as_bool().map(GraphValue::Bool),
        BehaviorTaskFieldKind::Int => value.as_i64().map(GraphValue::I64),
        BehaviorTaskFieldKind::Float => value.as_f64().map(GraphValue::F64),
        BehaviorTaskFieldKind::String => value
            .as_str()
            .map(|text| GraphValue::String(text.to_string())),
        BehaviorTaskFieldKind::Identifier => value.as_u64().map(GraphValue::U64),
        BehaviorTaskFieldKind::Enum { enum_type, members } => {
            let member = value.as_str()?;
            members
                .iter()
                .any(|candidate| candidate == member)
                .then(|| GraphValue::Enum(key_ref(&enum_choice_key(enum_type, member)).key))
        }
        BehaviorTaskFieldKind::AssetRef { .. } => None,
    }
}

/// The value an asset field edits from while it holds none.
pub(super) fn blank_asset(expected: &DescriptorRef) -> GraphValue {
    GraphValue::Asset(GraphAssetValue {
        asset: AssetId::NIL,
        expected: Some(expected.clone()),
    })
}
