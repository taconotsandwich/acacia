use super::*;

use crate::state::{ComponentReferenceValues, Node};

impl EditorState {
    /// Every serialized-reference field value the expanded node graph holds,
    /// grouped by node and component.
    ///
    /// `Inspection.Inspector.GetValue` reads one path out of this. Resolving a
    /// reference field needs the field-map layouts and reference schema the
    /// state owns, so the snapshot carries the resolved values instead of the
    /// metadata, and the query is answered without an editor session.
    pub(in crate::state) fn component_reference_values(&self) -> Vec<ComponentReferenceValues> {
        let mut entries = Vec::new();
        for node in &self.expanded_nodes {
            for component in node.components.keys() {
                if !self.component_declares_a_reference_field(component) {
                    continue;
                }
                entries.push(ComponentReferenceValues {
                    node_id: node.id.clone(),
                    component: component.clone(),
                    values: self.node_component_reference_values(node, component),
                });
            }
        }
        entries
    }

    fn component_declares_a_reference_field(&self, component: &str) -> bool {
        self.find_component_descriptor(component)
            .is_some_and(|descriptor| {
                descriptor
                    .fields
                    .iter()
                    .any(|field| field.ty.contains_reference())
            })
    }

    fn node_component_reference_values(
        &self,
        node: &Node,
        component: &str,
    ) -> Result<Vec<(String, SerializedReferenceFieldValue)>, String> {
        let roles = self
            .component_reference_roles(node, component)
            .map_err(|error| error.to_string())?;
        Ok(roles
            .into_iter()
            .map(|role| {
                let value = SerializedReferenceFieldValue {
                    reference_id: role.target,
                    concrete_type_id: (role.target != 0)
                        .then(|| {
                            node.refs
                                .get(role.target)
                                .map(SerializedReferenceEntry::type_id)
                        })
                        .flatten(),
                    declared_type: role.declared_type,
                };
                (role.path, value)
            })
            .collect())
    }
}
