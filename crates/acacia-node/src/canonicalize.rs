//! Rewrites authored component tables into the stable descriptor-id form.
//!
//! Players decode only descriptor-id component keys (`fields = { <field-id> =
//! ... }`); authored TOML uses human-readable component names with named
//! fields. Every producer of player-visible node data — the build's node
//! packer and the editor's viewport loader — canonicalizes through here so
//! the two agree on the wire form.

use acacia_api_desc::{DescriptorId, DescriptorKey};

use crate::file::{NodeFile, component_storage_key, encode_component_payload};
use crate::registry::NodeComponentRegistry;

/// Rewrite every name-keyed component on every node to its descriptor-id
/// storage form. Keys that already parse as descriptor ids pass through
/// unchanged. Components with no registered descriptor, or whose authored
/// fields violate the descriptor schema, are left out of the result and
/// reported as issues; callers decide whether issues warn (viewport) or
/// fail (build).
pub fn canonicalize_node_components(
    node_file: &NodeFile,
    registry: &NodeComponentRegistry,
) -> (NodeFile, Vec<String>) {
    let mut issues = Vec::new();
    let mut out = node_file.clone();
    for node in &mut out.nodes {
        let mut canonical = acacia_binary::Table::new();
        for (name, value) in node.components.iter() {
            if name.parse::<DescriptorId>().is_ok() {
                canonical.insert(name.clone(), value.clone());
                continue;
            }
            let descriptor = registry.get_by_name(name).or_else(|| {
                DescriptorKey::new(name.clone())
                    .ok()
                    .and_then(|key| registry.get_by_descriptor_key(&key))
            });
            match descriptor {
                Some(descriptor) => {
                    match encode_component_payload(&descriptor.component_descriptor, value.clone())
                    {
                        Ok(payload) => {
                            canonical
                                .insert(component_storage_key(descriptor.descriptor.id), payload);
                        }
                        Err(err) => {
                            issues.push(format!("component '{name}' on '{}': {err}", node.name));
                        }
                    }
                }
                None => issues.push(format!(
                    "component '{name}' on '{}': no runtime descriptor registered",
                    node.name
                )),
            }
        }
        node.components = canonical;
    }
    (out, issues)
}

#[cfg(test)]
#[path = "tests/canonicalize/mod.rs"]
mod tests;
