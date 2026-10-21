use acacia_api_desc::ComponentDescriptor;

use super::{EditorDiagnostic, Node, ScriptBehaviorEntry, DISABLED_COMPONENT_KEY};

pub(crate) fn component_descriptor_matches_name(
    descriptor: &ComponentDescriptor,
    name: &str,
) -> bool {
    descriptor.name == name
        || descriptor.key.as_str() == name
        || descriptor.id.to_string() == name
        || (!descriptor.display_name.is_empty() && descriptor.display_name == name)
}

pub fn editor_diagnostics_for_nodes(
    nodes: &[Node],
    component_descriptors: Option<&[ComponentDescriptor]>,
    script_behaviors: &[ScriptBehaviorEntry],
    script_behavior_discovery_error: Option<&str>,
) -> Vec<EditorDiagnostic> {
    let mut diagnostics = Vec::new();

    if let Some(component_descriptors) = component_descriptors {
        for node in nodes {
            let mut components = node.components.keys().collect::<Vec<_>>();
            components.sort();
            for component in components {
                if component == DISABLED_COMPONENT_KEY {
                    continue;
                }
                if !component_descriptors
                    .iter()
                    .any(|descriptor| component_descriptor_matches_name(descriptor, component))
                {
                    diagnostics.push(EditorDiagnostic::missing_component(node, component));
                }
            }
        }
    }

    if let Some(reason) = script_behavior_discovery_error {
        if nodes.iter().any(|node| {
            node.scripts.keys().any(|script| {
                !script_behaviors
                    .iter()
                    .any(|behavior| &behavior.full_name == script)
            })
        }) {
            diagnostics.push(EditorDiagnostic::script_manifest_unavailable(reason));
        }
        return diagnostics;
    }

    for node in nodes {
        let mut scripts = node.scripts.keys().collect::<Vec<_>>();
        scripts.sort();
        for script in scripts {
            if !script_behaviors
                .iter()
                .any(|behavior| behavior.full_name.as_str() == script.as_str())
            {
                diagnostics.push(EditorDiagnostic::missing_script(node, script));
            }
        }
    }

    diagnostics
}
