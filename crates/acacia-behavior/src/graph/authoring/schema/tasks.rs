//! What the task catalog puts in a schema: a node kind per typed task, a
//! palette entry per declared method leaf, and the check that a document's
//! typed nodes still match it.

use std::collections::HashSet;

use acacia_graph::{
    GraphDiagnostic, GraphDiagnostics, GraphDocument, GraphElementId, GraphValue, NodeKindDescriptor, PropertyChoice,
    PropertyChoiceSource, PropertyDescriptor, descriptor,
};

use super::super::catalog::{
    BehaviorTaskCatalog, BehaviorTaskChoices, BehaviorTaskFieldKind, BehaviorTaskManifestStatus, LeafCatalogEntry,
    TaskCatalogEntry, TaskCatalogField, blank_asset, enum_choice_key,
};
use super::super::keys::{BehaviorGraphDescriptorKeys as Keys, key_ref};
use super::claims;
use super::nodes::{leaf_property, node_kind, property, tree_parents};
use crate::engine::NATIVE_TASK_PREFIX;

const CATEGORY_TASKS: &str = "Tasks";
const CATEGORY_CONDITIONS: &str = "Conditions";

pub(super) fn task_kinds(catalog: &BehaviorTaskCatalog) -> Vec<NodeKindDescriptor> {
    catalog.tasks().iter().map(task_kind).collect()
}

fn task_kind(task: &TaskCatalogEntry) -> NodeKindDescriptor {
    NodeKindDescriptor {
        search_terms: vec![task.full_name.clone()],
        documentation: task.tooltip.clone(),
        ..node_kind(
            &format!("{}{}", Keys::TASK_KIND_PREFIX, task.id),
            &task.name,
            task.category.as_deref().unwrap_or(CATEGORY_TASKS),
            tree_parents(),
            task.fields.iter().map(field_property).collect(),
        )
    }
}

/// A field's row. A field with no default still has one, edited from its blank,
/// and until the author sets a required one the generic required check reports it.
fn field_property(field: &TaskCatalogField) -> PropertyDescriptor {
    let (value_type, choices, blank) = match &field.kind {
        BehaviorTaskFieldKind::Bool => (Keys::TYPE_BOOL, Vec::new(), GraphValue::Bool(false)),
        BehaviorTaskFieldKind::Int => (Keys::TYPE_INT, Vec::new(), GraphValue::I64(0)),
        BehaviorTaskFieldKind::Float => (Keys::TYPE_FLOAT, Vec::new(), GraphValue::F64(0.0)),
        BehaviorTaskFieldKind::String => (Keys::TYPE_STRING, Vec::new(), GraphValue::String(String::new())),
        BehaviorTaskFieldKind::Identifier => (Keys::TYPE_IDENTIFIER, Vec::new(), GraphValue::U64(0)),
        BehaviorTaskFieldKind::AssetRef { expected } => (Keys::TYPE_ASSET, Vec::new(), blank_asset(expected)),
        BehaviorTaskFieldKind::Choice { enum_type, members } => {
            let choices = members
                .iter()
                .map(|member| PropertyChoice {
                    value: key_ref(&enum_choice_key(enum_type, member)),
                    display_name: member.clone(),
                })
                .collect();
            return PropertyDescriptor {
                default_value: field.default.clone(),
                required: field.required,
                choices,
                ..property(&field_key(&field.name), &field.name, Keys::TYPE_ENUM)
            };
        }
    };
    PropertyDescriptor {
        default_value: field.default.clone(),
        required: field.required,
        choices,
        blank: Some(blank),
        choice_source: field.choices.as_ref().map(choice_source),
        ..property(&field_key(&field.name), &field.name, value_type)
    }
}

fn choice_source(choices: &BehaviorTaskChoices) -> PropertyChoiceSource {
    PropertyChoiceSource {
        domain: choices.domain.clone(),
        source: choices.source.clone(),
        from: choices.from.iter().map(|name| key_ref(&field_key(name)).key).collect(),
        filter: choices.filter.clone(),
        filter_from: choices.filter_from.as_ref().map(|name| key_ref(&field_key(name)).key),
    }
}

pub(super) fn field_key(name: &str) -> String {
    format!("{}{name}", Keys::TASK_FIELD_PREFIX)
}

/// A palette entry per method leaf a condition or task node can call. Actions
/// run from a state's lists, which take their names as text, and a leaf whose
/// name no key can spell is still reachable as text on a plain node.
pub(super) fn leaf_presets(catalog: &BehaviorTaskCatalog) -> Vec<NodeKindDescriptor> {
    let mut seen = HashSet::new();
    catalog
        .leaves()
        .iter()
        .filter_map(|leaf| {
            let (kind, category) = match leaf.kind.as_str() {
                "condition" => (Keys::NODE_CONDITION, CATEGORY_CONDITIONS),
                "task" => (Keys::NODE_TASK, CATEGORY_TASKS),
                _ => return None,
            };
            let key = format!("{}{}.{}", Keys::LEAF_PRESET_PREFIX, leaf.owner, leaf.name);
            descriptor(&key).ok()?;
            seen.insert(key.clone())
                .then(|| leaf_preset(leaf, &key, kind, category))
        })
        .collect()
}

fn leaf_preset(leaf: &LeafCatalogEntry, key: &str, kind: &str, category: &str) -> NodeKindDescriptor {
    NodeKindDescriptor {
        search_terms: vec![leaf.owner.clone()],
        documentation: leaf.tooltip.clone(),
        instance_kind: Some(key_ref(kind)),
        ..node_kind(
            key,
            &leaf.name,
            leaf.category.as_deref().unwrap_or(category),
            tree_parents(),
            vec![leaf_property("Leaf", Some(&leaf.name))],
        )
    }
}

/// Typed nodes against the catalog. A node whose task is gone stays in the
/// document with its values, so restoring the task restores the graph, and says
/// here why it cannot run rather than disappearing from the palette silently.
pub(super) fn check_tasks(catalog: &BehaviorTaskCatalog, graph: &GraphDocument, out: &mut GraphDiagnostics) {
    if let BehaviorTaskManifestStatus::Broken(path, reason) = catalog.status() {
        out.push(GraphDiagnostic::error(
            "behavior.task_manifest_broken",
            format!("cannot read {}: {reason}", path.display()),
        ));
    }
    for problem in catalog.problems() {
        out.push(GraphDiagnostic::error("behavior.task_catalog_problem", problem.clone()));
    }
    for node in &graph.nodes {
        let Some(id) = node.kind.key.as_str().strip_prefix(Keys::TASK_KIND_PREFIX) else {
            continue;
        };
        let Some(task) = catalog.task(id) else {
            out.push(
                GraphDiagnostic::error("behavior.task_absent", absent_reason(catalog, id))
                    .with_element(GraphElementId::Node(node.id)),
            );
            continue;
        };
        for (key, value) in &node.properties {
            let Some(name) = key.as_str().strip_prefix(Keys::TASK_FIELD_PREFIX) else {
                continue;
            };
            let problem = match task.field(name) {
                None => Some((
                    "behavior.task_field_unknown",
                    format!("task '{id}' has no field '{name}'"),
                )),
                Some(field) if !field.kind.accepts(value) => Some((
                    "behavior.task_field_kind",
                    format!("field '{name}' of task '{id}' does not take this value"),
                )),
                Some(_) => None,
            };
            if let Some((code, message)) = problem {
                out.push(
                    GraphDiagnostic::error(code, message)
                        .with_element(GraphElementId::Node(node.id))
                        .with_property(key_ref(key.as_str())),
                );
            }
        }
    }
    claims::check_claims(catalog, graph, out);
}

fn absent_reason(catalog: &BehaviorTaskCatalog, id: &str) -> String {
    if id.starts_with(NATIVE_TASK_PREFIX) {
        return format!("no engine package of this project has task '{id}'");
    }
    match catalog.status() {
        BehaviorTaskManifestStatus::Loaded => {
            format!("the project's scripts declare no task '{id}'")
        }
        BehaviorTaskManifestStatus::Absent => {
            format!("task '{id}' cannot be checked until the project's scripts are built")
        }
        BehaviorTaskManifestStatus::Broken(..) => {
            format!("task '{id}' cannot be checked while the task manifest is broken")
        }
    }
}
