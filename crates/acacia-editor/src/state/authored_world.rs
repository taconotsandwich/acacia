//! The authored world as a view shows it, kept to tell what a later one
//! changed.

use std::sync::Arc;

use acacia_node::{NodeData, NodeSettings};
use uuid::Uuid;

use super::{DISABLED_COMPONENT_KEY, EditorState, Node, Revised};

/// The open world's document and its authored nodes. A clone shares both, and
/// so do a world and the one an edit makes of it, but for the nodes the edit
/// changed.
#[derive(Clone, Debug)]
pub struct AuthoredWorld {
    document: Uuid,
    name: String,
    settings: NodeSettings,
    nodes: Revised<Vec<Arc<Node>>>,
}

impl EditorState {
    /// The open world as authored, or `None` when none is open.
    pub fn authored_world(&self) -> Option<AuthoredWorld> {
        let document = self.world_document.as_ref()?;
        Some(AuthoredWorld {
            document: document.id,
            name: document.name.clone(),
            settings: document.settings.clone(),
            nodes: self.nodes.clone(),
        })
    }
}

impl AuthoredWorld {
    /// The nodes whose names, active states, transforms or component values
    /// differ from those of `earlier`, as saved, each with only the components
    /// that differ and, when inactive, the marker that says so. `None` when
    /// anything else differs: the document, which nodes there are, their
    /// order, which components one has, or any other part of one.
    pub fn edits_since(&self, earlier: &Self) -> Option<Vec<NodeData>> {
        if self.document != earlier.document || self.name != earlier.name || self.settings != earlier.settings {
            return None;
        }
        if self.nodes.revision() == earlier.nodes.revision() {
            return Some(Vec::new());
        }
        if self.nodes.len() != earlier.nodes.len() {
            return None;
        }
        let mut edited = Vec::new();
        for (node, before) in self.nodes.iter().zip(earlier.nodes.iter()) {
            if Arc::ptr_eq(node, before) {
                continue;
            }
            if !differs_in_values_alone(node, before) {
                return None;
            }
            if same_transform(node, before)
                && node.components == before.components
                && node.name == before.name
                && node.active == before.active
            {
                continue;
            }
            let mut data = node.to_node_data().ok()?;
            data.components.retain(|key, _| {
                key == DISABLED_COMPONENT_KEY || node.components.get(key) != before.components.get(key)
            });
            edited.push(data);
        }
        Some(edited)
    }
}

/// Whether two nodes agree in all they save but their names, active states,
/// transforms and the values of their components. Their inspector rows are made from what is
/// compared here. An instance takes its name, state and components from its
/// source too, so one agrees only with equal ones.
fn differs_in_values_alone(node: &Node, before: &Node) -> bool {
    let Node {
        id,
        name,
        active,
        parent_id,
        order,
        dimension,
        position: _,
        rotation: _,
        scale: _,
        transform_2d,
        components,
        scripts,
        refs,
        instance,
        overrides,
        inspector_fields: _,
    } = node;
    *id == before.id
        && *parent_id == before.parent_id
        && *order == before.order
        && *dimension == before.dimension
        && transform_2d.is_some() == before.transform_2d.is_some()
        && component_names(components).eq(component_names(&before.components))
        && (instance.is_none() || *name == before.name && *active == before.active && *components == before.components)
        && *scripts == before.scripts
        && *refs == before.refs
        && *instance == before.instance
        && *overrides == before.overrides
}

/// The components of a node, without the marker for an inactive one.
fn component_names(components: &acacia_binary::Table) -> impl Iterator<Item = &String> {
    components.keys().filter(|key| *key != DISABLED_COMPONENT_KEY)
}

fn same_transform(node: &Node, before: &Node) -> bool {
    node.position == before.position
        && node.rotation == before.rotation
        && node.scale == before.scale
        && node.transform_2d == before.transform_2d
}
