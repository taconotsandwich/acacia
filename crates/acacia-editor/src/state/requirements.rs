//! What a script or component requires (`[RequireComponent]` in C#,
//! `#[script(requires(..))]` in Rust), as the editor applies it: attaching
//! adds every missing requirement in the same command, so one undo takes them
//! all back, and removing something that another script or component on the
//! node still requires is refused.

use acacia_api_desc::{ComponentDescriptor, DescriptorKey};

use super::component_tables::{component_default_table, seed_script_table};
use super::console::ConsoleEntry;
use super::script_model::{script_attaches_to, ScriptBehaviorEntry};
use super::{
    component_attaches_to, dimension_label, EditorState, EditorStateError, Node, NodeDimension,
};

/// What one requirement names: a script, a native component, or a group that
/// any of its member components satisfies.
enum Requirement<'a> {
    Script(&'a ScriptBehaviorEntry),
    Component(&'a ComponentDescriptor),
    Group(Vec<&'a ComponentDescriptor>),
}

impl EditorState {
    /// Add to `node` everything `descriptor` requires that it lacks, and what
    /// those require in turn, seeded with their defaults. Returns the names
    /// added, in the order they were added.
    pub(super) fn add_missing_requirements(
        &mut self,
        node: &mut Node,
        descriptor: &ComponentDescriptor,
    ) -> Result<Vec<String>, EditorStateError> {
        let mut added = Vec::new();
        let mut unvisited = vec![descriptor.clone()];
        while let Some(dependent) = unvisited.pop() {
            for required in &dependent.required {
                if self.node_holds(node, &required.key) {
                    continue;
                }
                match self.add_requirement(node, &required.key) {
                    Ok((name, descriptor)) => {
                        added.push(name);
                        unvisited.push(descriptor);
                    }
                    Err(reason) => {
                        let error = EditorStateError::UnresolvedRequirement {
                            dependent: dependent.name.clone(),
                            required: required.key.as_str().to_string(),
                            reason,
                        };
                        self.console_entries
                            .push(ConsoleEntry::warn(format!("{error}."), "inspector"));
                        return Err(error);
                    }
                }
            }
        }
        Ok(added)
    }

    /// Refuse to take `removed` (a script or component name as the node stores
    /// it) off node `node_id` while another script or component there requires
    /// it and nothing else on the node satisfies that requirement.
    pub(super) fn refuse_removal_while_required(
        &mut self,
        node_id: &str,
        removed: &str,
    ) -> Result<(), EditorStateError> {
        let Some(node) = self.expanded_nodes.iter().find(|node| node.id == node_id) else {
            return Ok(());
        };
        let mut remaining = node.clone();
        if remaining.scripts.remove(removed).is_none() {
            remaining.components.remove(removed);
        }
        let dependent = self
            .held_descriptors(&remaining)
            .into_iter()
            .find(|(_, descriptor)| {
                descriptor.required.iter().any(|required| {
                    self.node_holds(node, &required.key)
                        && !self.node_holds(&remaining, &required.key)
                })
            })
            .map(|(name, _)| name);
        let Some(dependent) = dependent else {
            return Ok(());
        };
        let error = EditorStateError::RequiredByAttached {
            required: removed.to_string(),
            dependent,
        };
        self.console_entries
            .push(ConsoleEntry::warn(format!("{error}."), "inspector"));
        Err(error)
    }

    /// Whether `node` holds what `key` names: that script or component, or a
    /// member of that group.
    pub(super) fn node_holds(&self, node: &Node, key: &DescriptorKey) -> bool {
        self.held_descriptors(node)
            .into_iter()
            .any(|(_, descriptor)| {
                descriptor.key == *key || descriptor.groups.iter().any(|group| group.key == *key)
            })
    }

    /// Every script and component on `node` whose descriptor the editor knows,
    /// by the name the node stores it under.
    fn held_descriptors<'a>(&'a self, node: &Node) -> Vec<(String, &'a ComponentDescriptor)> {
        let scripts = node.scripts.keys().filter_map(|name| {
            self.script_behaviors
                .iter()
                .find(|behavior| behavior.full_name == *name)
                .map(|behavior| (name.clone(), &behavior.descriptor))
        });
        let components = node.components.keys().filter_map(|name| {
            self.find_component_descriptor(name)
                .map(|descriptor| (name.clone(), descriptor))
        });
        scripts.chain(components).collect()
    }

    fn resolve_requirement(&self, key: &DescriptorKey) -> Option<Requirement<'_>> {
        if let Some(behavior) = self
            .script_behaviors
            .iter()
            .find(|behavior| behavior.descriptor.key == *key)
        {
            return Some(Requirement::Script(behavior));
        }
        let components = self
            .component_manifest
            .as_ref()
            .map(|manifest| manifest.components.as_slice())
            .unwrap_or_default();
        if let Some(descriptor) = components.iter().find(|descriptor| descriptor.key == *key) {
            return Some(Requirement::Component(descriptor));
        }
        let members = components
            .iter()
            .filter(|descriptor| descriptor.groups.iter().any(|group| group.key == *key))
            .collect::<Vec<_>>();
        (!members.is_empty()).then_some(Requirement::Group(members))
    }

    /// Insert the one requirement `key` names into `node`, returning the name
    /// it is stored under and its descriptor, or why it cannot be added.
    fn add_requirement(
        &self,
        node: &mut Node,
        key: &DescriptorKey,
    ) -> Result<(String, ComponentDescriptor), String> {
        let node_dim = node.dimension();
        match self.resolve_requirement(key) {
            Some(Requirement::Script(behavior)) => {
                if !script_attaches_to(behavior.attach_rule(), node_dim) {
                    return Err(cannot_attach(node_dim));
                }
                node.scripts.insert(
                    behavior.full_name.clone(),
                    acacia_binary::Value::Table(seed_script_table(behavior)),
                );
                Ok((behavior.full_name.clone(), behavior.descriptor.clone()))
            }
            Some(Requirement::Component(descriptor)) => {
                if !component_attaches_to(descriptor.dimension, node_dim) {
                    return Err(cannot_attach(node_dim));
                }
                node.components.insert(
                    descriptor.name.clone(),
                    acacia_binary::Value::Table(component_default_table(descriptor)),
                );
                Ok((descriptor.name.clone(), descriptor.clone()))
            }
            Some(Requirement::Group(members)) => {
                let names = members
                    .iter()
                    .map(|member| member.name.as_str())
                    .collect::<Vec<_>>();
                Err(format!("is a group; add one of {} first", names.join(", ")))
            }
            None => Err("is neither a compiled script nor a known component".to_string()),
        }
    }
}

fn cannot_attach(node_dim: NodeDimension) -> String {
    format!("cannot attach to a {} node", dimension_label(node_dim))
}

/// The tail of a status line naming what an attach added beside the item
/// itself, empty when it added nothing else.
pub(super) fn with_requirements(added: &[String]) -> String {
    if added.is_empty() {
        String::new()
    } else {
        format!(" with {}", added.join(", "))
    }
}
