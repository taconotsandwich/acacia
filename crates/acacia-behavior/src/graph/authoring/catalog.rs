//! The typed tasks and method leaves a project's scripts declare, as the
//! weaver wrote them. Palettes and field rows come from here and nowhere else,
//! so the editor and the runtime never hold separate task definitions.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use acacia_core::AssetId;
use acacia_graph::{DescriptorRef, GraphAssetValue, GraphValue, descriptor};
use serde::Deserialize;

use super::BEHAVIOR_TASK_MANIFEST_SCHEMA;
use super::keys::{BehaviorGraphDescriptorKeys as Keys, key_ref};
use crate::engine::{NATIVE_TASK_PREFIX, NativeTaskType};

pub const BEHAVIOR_TASK_MANIFEST_FILE: &str = "behavior_task_manifest.json";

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
pub struct TaskCatalogEntry {
    pub id: String,
    pub full_name: String,
    pub name: String,
    pub category: Option<String>,
    pub tooltip: Option<String>,
    pub fields: Vec<TaskCatalogField>,
}

impl TaskCatalogEntry {
    pub fn field(&self, name: &str) -> Option<&TaskCatalogField> {
        self.fields.iter().find(|field| field.name == name)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct TaskCatalogField {
    pub name: String,
    pub kind: BehaviorTaskFieldKind,
    pub required: bool,
    /// The value a new node starts with. A required field has none, and neither
    /// has an optional one the manifest defaults to null.
    pub default: Option<GraphValue>,
    /// Where the field's values come from, when the assets it references say.
    pub choices: Option<BehaviorTaskChoices>,
    /// What the field's value claims while its task runs.
    pub claim: Option<BehaviorTaskClaim>,
}

/// Declares that a field's choices come from the assets other fields hold. The
/// editor of `domain` reads them; the behavior domain only passes this along.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BehaviorTaskChoices {
    pub domain: String,
    pub source: String,
    pub from: Vec<String>,
    #[serde(default)]
    pub filter: Option<String>,
    #[serde(default)]
    pub filter_from: Option<String>,
}

/// Declares that a running task owns what a field's value names, so a second
/// task claiming the same thing at the same time cannot also have it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BehaviorTaskClaim {
    /// Claims conflict only within one group.
    pub group: String,
    /// The fields that, with this one, say what is claimed.
    #[serde(default)]
    pub with: Vec<String>,
    /// The enum field that says whether the task keeps its claim while it runs;
    /// without one it always does.
    #[serde(default)]
    pub held_while: Option<String>,
    /// The member of `held_while` under which the task keeps its claim.
    #[serde(default)]
    pub held_value: Option<String>,
    /// Whether an identifier of zero claims nothing.
    #[serde(default)]
    pub zero_is_free: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BehaviorTaskFieldKind {
    Bool,
    Int,
    Float,
    String,
    Choice { enum_type: String, members: Vec<String> },
    AssetRef { expected: DescriptorRef },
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
            (Self::Choice { enum_type, members }, GraphValue::Enum(key)) => members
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
pub struct LeafCatalogEntry {
    pub owner: String,
    pub name: String,
    pub kind: String,
    pub category: Option<String>,
    pub tooltip: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BehaviorTaskCatalog {
    status: BehaviorTaskManifestStatus,
    tasks: Vec<TaskCatalogEntry>,
    leaves: Vec<LeafCatalogEntry>,
    /// Why task types given to the catalog are not in it.
    problems: Vec<String>,
}

impl BehaviorTaskCatalog {
    /// The catalog of a project with no manifest to read.
    pub fn absent() -> Self {
        Self {
            status: BehaviorTaskManifestStatus::Absent,
            tasks: Vec::new(),
            leaves: Vec::new(),
            problems: Vec::new(),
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
                problems: Vec::new(),
            },
            Err(reason) => Self::broken(path, reason),
        }
    }

    fn broken(path: PathBuf, reason: String) -> Self {
        Self {
            status: BehaviorTaskManifestStatus::Broken(path, reason),
            tasks: Vec::new(),
            leaves: Vec::new(),
            problems: Vec::new(),
        }
    }

    /// The catalog with the engine's native task types listed beside the
    /// project's. Ids under `acacia.` belong to engine tasks, so a project row
    /// that takes one is left out as a problem, as is a native type the
    /// catalog cannot list.
    pub fn with_native_tasks(mut self, task_types: &[NativeTaskType]) -> Self {
        let (refused, tasks): (Vec<_>, Vec<_>) = std::mem::take(&mut self.tasks)
            .into_iter()
            .partition(|task| task.id.starts_with(NATIVE_TASK_PREFIX));
        self.tasks = tasks;
        for task in refused {
            self.problems.push(format!(
                "the project's scripts declare task type '{}', but ids under '{NATIVE_TASK_PREFIX}' belong to \
                 engine tasks",
                task.id
            ));
        }
        for task_type in task_types {
            let listed = match self.task(task_type.id()) {
                Some(_) => Err(format!("task type '{}' is declared twice", task_type.id())),
                None => native_task(task_type).and_then(parse_task),
            };
            match listed {
                Ok(task) => self.tasks.push(task),
                Err(reason) => self.problems.push(reason),
            }
        }
        self
    }

    pub fn status(&self) -> &BehaviorTaskManifestStatus {
        &self.status
    }

    pub fn tasks(&self) -> &[TaskCatalogEntry] {
        &self.tasks
    }

    pub fn task(&self, id: &str) -> Option<&TaskCatalogEntry> {
        self.tasks.iter().find(|task| task.id == id)
    }

    pub fn leaves(&self) -> &[LeafCatalogEntry] {
        &self.leaves
    }

    /// Why task types given to the catalog are not in it, one sentence each.
    pub fn problems(&self) -> &[String] {
        &self.problems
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
    choices: Option<BehaviorTaskChoices>,
    claim: Option<BehaviorTaskClaim>,
}

#[derive(Deserialize)]
struct ManifestLeaf {
    owner: String,
    name: String,
    kind: String,
    category: Option<String>,
    tooltip: Option<String>,
}

fn parse(text: &str) -> Result<(Vec<TaskCatalogEntry>, Vec<LeafCatalogEntry>), String> {
    let document: ManifestDocument = serde_json::from_str(text).map_err(|error| error.to_string())?;
    if document.schema_version != BEHAVIOR_TASK_MANIFEST_SCHEMA {
        return Err(format!(
            "schema version {} is not the supported {BEHAVIOR_TASK_MANIFEST_SCHEMA}",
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
        .map(|leaf| LeafCatalogEntry {
            owner: leaf.owner,
            name: leaf.name,
            kind: leaf.kind,
            category: leaf.category,
            tooltip: leaf.tooltip,
        })
        .collect();
    Ok((tasks, leaves))
}

/// A native task type in the manifest's terms, so the catalog lists it by the
/// rules it reads the managed manifest with. Its id is also its search name.
fn native_task(task_type: &NativeTaskType) -> Result<ManifestTask, String> {
    let id = task_type.id();
    let listing = task_type.listing();
    let declared = task_type.fields();
    if let Some(name) = listing
        .fields
        .keys()
        .find(|name| declared.iter().all(|field| field.name() != name.as_str()))
    {
        return Err(format!("task type '{id}' describes the undeclared field '{name}'"));
    }
    let fields = declared
        .iter()
        .map(|field| {
            let described = listing.fields.get(field.name());
            ManifestField {
                name: field.name().to_string(),
                kind: field.manifest_kind().to_string(),
                required: field.required(),
                default: field.manifest_default(),
                asset_type: field.asset_type().map(str::to_string),
                enum_type: described.and_then(|field| field.enum_type.clone()),
                values: field.members().to_vec(),
                choices: described.and_then(|field| field.choices.clone()),
                claim: described.and_then(|field| field.claim.clone()),
            }
        })
        .collect();
    Ok(ManifestTask {
        id: id.to_string(),
        full_name: id.to_string(),
        name: listing.name.clone().unwrap_or_else(|| id.to_string()),
        category: listing.category.clone(),
        tooltip: listing.tooltip.clone(),
        fields,
    })
}

/// A task is a node kind and its fields are properties, so an id or a name no
/// descriptor key can spell is a broken manifest rather than a missing row.
fn parse_task(task: ManifestTask) -> Result<TaskCatalogEntry, String> {
    let id = task.id;
    descriptor(&format!("{}{id}", Keys::TASK_KIND_PREFIX))
        .map_err(|error| format!("task type '{id}' cannot be a node kind: {error}"))?;
    let mut fields = Vec::with_capacity(task.fields.len());
    for field in task.fields {
        fields.push(parse_field(field).map_err(|reason| format!("task type '{id}': {reason}"))?);
    }
    check_field_references(&fields).map_err(|reason| format!("task type '{id}': {reason}"))?;
    Ok(TaskCatalogEntry {
        id,
        full_name: task.full_name,
        name: task.name,
        category: task.category,
        tooltip: task.tooltip,
        fields,
    })
}

fn parse_field(field: ManifestField) -> Result<TaskCatalogField, String> {
    let name = field.name;
    descriptor(&format!("{}{name}", Keys::TASK_FIELD_PREFIX))
        .map_err(|error| format!("field '{name}' cannot be a property: {error}"))?;
    let kind = match field.kind.as_str() {
        "bool" => BehaviorTaskFieldKind::Bool,
        "int" => BehaviorTaskFieldKind::Int,
        "float" => BehaviorTaskFieldKind::Float,
        "string" => BehaviorTaskFieldKind::String,
        "identifier" => BehaviorTaskFieldKind::Identifier,
        "choice" => {
            let enum_type = field
                .enum_type
                .ok_or_else(|| format!("choice field '{name}' names no enum type"))?;
            for member in &field.values {
                descriptor(&enum_choice_key(&enum_type, member))
                    .map_err(|error| format!("field '{name}' member '{member}' cannot be a choice: {error}"))?;
            }
            BehaviorTaskFieldKind::Choice {
                enum_type,
                members: field.values,
            }
        }
        "assetRef" => {
            let asset_type = field
                .asset_type
                .ok_or_else(|| format!("asset field '{name}' names no asset type"))?;
            let expected = descriptor(&asset_type)
                .map_err(|error| format!("field '{name}' asset type '{asset_type}' is not usable: {error}"))?;
            BehaviorTaskFieldKind::AssetRef { expected }
        }
        other => return Err(format!("field '{name}' has the unknown kind '{other}'")),
    };
    if field.required && field.default.is_some() {
        return Err(format!("required field '{name}' declares a default"));
    }
    let default = match &field.default {
        Some(value) => {
            Some(default_value(&kind, value).ok_or_else(|| format!("field '{name}' declares the default {value}"))?)
        }
        None => None,
    };
    Ok(TaskCatalogField {
        name,
        kind,
        required: field.required,
        default,
        choices: field.choices,
        claim: field.claim,
    })
}

/// What a field's choices or claim names among its task's other fields.
fn check_field_references(fields: &[TaskCatalogField]) -> Result<(), String> {
    let kind = |name: &str| fields.iter().find(|field| field.name == name).map(|f| &f.kind);
    for field in fields {
        let name = &field.name;
        if let Some(choices) = &field.choices {
            if choices.from.is_empty() {
                return Err(format!("field '{name}' reads its choices from no field"));
            }
            for from in &choices.from {
                if !matches!(kind(from), Some(BehaviorTaskFieldKind::AssetRef { .. })) {
                    return Err(format!(
                        "field '{name}' reads its choices from '{from}', which is no asset field"
                    ));
                }
            }
            if let Some(filter) = choices.filter_from.as_deref().filter(|f| kind(f).is_none()) {
                return Err(format!("field '{name}' filters by the unknown field '{filter}'"));
            }
        }
        if let Some(claim) = &field.claim {
            if let Some(with) = claim.with.iter().find(|with| kind(with).is_none()) {
                return Err(format!("field '{name}' claims with the unknown field '{with}'"));
            }
            let held = match (&claim.held_while, &claim.held_value) {
                (None, None) => true,
                (Some(held), Some(value)) => matches!(
                    kind(held),
                    Some(BehaviorTaskFieldKind::Choice { members, .. }) if members.contains(value)
                ),
                _ => false,
            };
            if !held {
                return Err(format!(
                    "field '{name}' holds its claim under a value its task has no field for"
                ));
            }
        }
    }
    Ok(())
}

fn default_value(kind: &BehaviorTaskFieldKind, value: &serde_json::Value) -> Option<GraphValue> {
    match kind {
        BehaviorTaskFieldKind::Bool => value.as_bool().map(GraphValue::Bool),
        BehaviorTaskFieldKind::Int => value.as_i64().map(GraphValue::I64),
        BehaviorTaskFieldKind::Float => value.as_f64().map(GraphValue::F64),
        BehaviorTaskFieldKind::String => value.as_str().map(|text| GraphValue::String(text.to_string())),
        BehaviorTaskFieldKind::Identifier => value.as_u64().map(GraphValue::U64),
        BehaviorTaskFieldKind::Choice { enum_type, members } => {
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
