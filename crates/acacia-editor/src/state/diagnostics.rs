use std::borrow::Borrow;

use acacia_api_desc::ComponentDescriptor;

use super::{DISABLED_COMPONENT_KEY, EditorDiagnostic, Node, ScriptBehaviorEntry};

pub(crate) fn component_descriptor_matches_name(descriptor: &ComponentDescriptor, name: &str) -> bool {
    descriptor.name == name
        || descriptor.key.as_str() == name
        || uuid::Uuid::try_parse(name).is_ok_and(|uuid| descriptor.id.value() == uuid)
}

pub fn editor_diagnostics_for_nodes<N: Borrow<Node>>(
    nodes: &[N],
    component_descriptors: Option<&[ComponentDescriptor]>,
    script_behaviors: &[ScriptBehaviorEntry],
    script_behavior_discovery_error: Option<&str>,
) -> Vec<EditorDiagnostic> {
    let mut diagnostics = Vec::new();

    if let Some(component_descriptors) = component_descriptors {
        for node in nodes.iter().map(Borrow::<Node>::borrow) {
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
        if nodes.iter().map(Borrow::<Node>::borrow).any(|node| {
            node.scripts
                .keys()
                .any(|script| !script_behaviors.iter().any(|behavior| behavior.is_named(script)))
        }) {
            diagnostics.push(EditorDiagnostic::script_manifest_unavailable(reason));
        }
        return diagnostics;
    }

    for node in nodes.iter().map(Borrow::<Node>::borrow) {
        let mut scripts = node.scripts.keys().collect::<Vec<_>>();
        scripts.sort();
        for script in scripts {
            if !script_behaviors.iter().any(|behavior| behavior.is_named(script)) {
                diagnostics.push(EditorDiagnostic::missing_script(node, script));
            }
        }
    }

    diagnostics
}
