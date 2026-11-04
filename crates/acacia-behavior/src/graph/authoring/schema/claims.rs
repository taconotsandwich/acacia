//! What two tasks claim at once. The only tasks a document alone proves to run
//! together are the direct leaves of one `Parallel`: they start in child order
//! within one tick, and the earlier one keeps what it claims for as long as it
//! runs, so the later one can only fail or take it away.
//!
//! Nothing else is decidable here. Sibling states never run together, siblings
//! of a sequence run one after another, regions run their state machines at
//! their own pace, and tasks whose claims differ by value may still name one
//! thing at run time, as two target ids may name one entity.

use acacia_graph::{GraphDiagnostic, GraphDiagnostics, GraphDocument, GraphElementId, GraphNode};
use acacia_graph::{GraphValue, NodeId};

use super::super::catalog::{
    BehaviorTaskCatalog, BehaviorTaskClaim, BehaviorTaskField, BehaviorTaskFieldKind,
    BehaviorTaskType, enum_choice_key,
};
use super::super::keys::{BehaviorGraphDescriptorKeys as Keys, key_ref};
use super::tasks::field_key;

/// A claim an earlier child of the `Parallel` still holds.
struct Held {
    group: String,
    claimed: Vec<String>,
    node: NodeId,
}

pub(super) fn check_claims(
    catalog: &BehaviorTaskCatalog,
    graph: &GraphDocument,
    out: &mut GraphDiagnostics,
) {
    for parallel in &graph.nodes {
        if parallel.kind.key.as_str() != Keys::NODE_PARALLEL {
            continue;
        }
        let mut held = Vec::<Held>::new();
        for child in graph.children(Some(parallel.id)) {
            let Some(task) = child
                .kind
                .key
                .as_str()
                .strip_prefix(Keys::TASK_KIND_PREFIX)
                .and_then(|id| catalog.task(id))
            else {
                continue;
            };
            for field in &task.fields {
                let Some(claim) = &field.claim else {
                    continue;
                };
                let Some(claimed) = claimed_by(task, child, field, claim) else {
                    continue;
                };
                if let Some(holder) = held
                    .iter()
                    .find(|held| held.group == claim.group && held.claimed == claimed)
                {
                    out.push(
                        GraphDiagnostic::warning(
                            "behavior.task_claim_conflict",
                            format!(
                                "field '{}' of task '{}' claims what task node {} already holds \
                                 in this Parallel, so one of them cannot run as authored",
                                field.name, task.id, holder.node
                            ),
                        )
                        .with_element(GraphElementId::Node(child.id))
                        .with_property(key_ref(&field_key(&field.name))),
                    );
                } else if holds(task, child, claim) {
                    held.push(Held {
                        group: claim.group.clone(),
                        claimed,
                        node: child.id,
                    });
                }
            }
        }
    }
}

/// What `field` of `node` claims, value by value; `None` while it claims nothing.
fn claimed_by(
    task: &BehaviorTaskType,
    node: &GraphNode,
    field: &BehaviorTaskField,
    claim: &BehaviorTaskClaim,
) -> Option<Vec<String>> {
    let own = value_of(node, field)?;
    if own.is_nil_reference() || (claim.zero_is_free && own == GraphValue::U64(0)) {
        return None;
    }
    let mut claimed = vec![claim_text(&own)];
    for with in &claim.with {
        let with = task.field(with)?;
        claimed.push(
            value_of(node, with)
                .as_ref()
                .map_or_else(String::new, claim_text),
        );
    }
    Some(claimed)
}

/// Whether the task keeps its claim while it runs rather than giving it up at once.
fn holds(task: &BehaviorTaskType, node: &GraphNode, claim: &BehaviorTaskClaim) -> bool {
    let (Some(field), Some(value)) = (&claim.held_while, &claim.held_value) else {
        return true;
    };
    let Some(field) = task.field(field) else {
        return true;
    };
    let BehaviorTaskFieldKind::Enum { enum_type, .. } = &field.kind else {
        return true;
    };
    matches!(
        value_of(node, field),
        Some(GraphValue::Enum(held)) if held.as_str() == enum_choice_key(enum_type, value)
    )
}

fn value_of(node: &GraphNode, field: &BehaviorTaskField) -> Option<GraphValue> {
    let key = key_ref(&field_key(&field.name)).key;
    node.properties
        .get(&key)
        .cloned()
        .or_else(|| field.default.clone())
}

/// A value as a claim compares it. An asset is its id, whatever type it was
/// expected to be.
fn claim_text(value: &GraphValue) -> String {
    match value {
        GraphValue::Asset(asset) => asset.asset.to_string(),
        GraphValue::U64(value) => value.to_string(),
        GraphValue::String(value) => value.clone(),
        other => format!("{other:?}"),
    }
}
