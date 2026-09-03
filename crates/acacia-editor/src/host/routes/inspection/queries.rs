//! Inspection queries answered from a published snapshot.
//!
//! These live inside the inspection route module rather than beside the other
//! snapshot answers because the schema, script and registry value shapers they
//! reuse are module-private to inspection by architectural contract.
//! [`crate::host::queries`] fans out to [`answer`] and never sees a session.

use std::collections::HashSet;

use acacia_editor_protocol::routes::InspectionRoute;
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
};

use super::args::node_targets_arg;
use super::registry::inspector_editor_descriptor_value;
use super::schema::{
    attached_component_descriptors, component_schema_value, inspector_context_value,
};
use super::scripts::node_scripts_value;
use crate::host::{object, string_arg};
use crate::state::EditorPanelSnapshot;

pub(in crate::host) fn answer(
    snapshot: &EditorPanelSnapshot,
    route: InspectionRoute,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    Some(match route {
        InspectionRoute::InspectionInspectorInspect => inspect(snapshot, request),
        InspectionRoute::InspectionInspectorGetComponentSchemas => {
            component_schemas(snapshot, request)
        }
        InspectionRoute::InspectionInspectorGetAttachableComponents => {
            attachable_components(snapshot, request)
        }
        InspectionRoute::InspectionInspectorGetAttachableScripts => {
            attachable_scripts(snapshot, request)
        }
        InspectionRoute::InspectionInspectorEditorRegistryGetRegisteredEditors => {
            registered_editors(snapshot)
        }
        _ => return None,
    })
}

pub(in crate::host) fn inspect(
    snapshot: &EditorPanelSnapshot,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    let targets = match node_targets_arg(request) {
        Ok(targets) => targets,
        Err(response) => return response,
    };
    for target in &targets {
        if !snapshot.nodes.iter().any(|node| node.id == *target) {
            return missing_node_response(target);
        }
    }
    let mut context = if snapshot.component_manifest_available {
        inspector_context_value(snapshot, &targets)
    } else {
        object([
            (
                "nodes",
                EditorHostValue::List(
                    targets
                        .iter()
                        .cloned()
                        .map(EditorHostValue::String)
                        .collect(),
                ),
            ),
            ("components", EditorHostValue::List(Vec::new())),
        ])
    };
    // Attached C# scripts live in a separate table from native components;
    // surface them so an agent can read back what AttachScript wrote.
    if let EditorHostValue::Object(ref mut fields) = context {
        fields.insert(
            "scripts".to_string(),
            node_scripts_value(snapshot, &targets),
        );
        // Surface any registered custom inspector editors (OnInspectorGUI) so
        // the UI can render one in place of the generated fields for a
        // matching component. Each editor carries its target
        // `componentType.stableId`; the per-component schema this route
        // returns carries the same id, so the UI matches them up.
        fields.insert(
            "customEditors".to_string(),
            EditorHostValue::List(
                snapshot
                    .inspector_editors
                    .iter()
                    .cloned()
                    .map(inspector_editor_descriptor_value)
                    .collect(),
            ),
        );
    }
    EditorHostResponse::success(Some(context))
}

pub(in crate::host) fn component_schemas(
    snapshot: &EditorPanelSnapshot,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    let entity = match string_arg(request, "node") {
        Ok(entity) => entity,
        Err(response) => return response,
    };
    let Some(node) = snapshot.nodes.iter().find(|node| node.id == entity) else {
        return missing_node_response(&entity);
    };
    let schemas = attached_component_descriptors(node, &snapshot.component_descriptors)
        .into_iter()
        .map(component_schema_value)
        .collect();
    EditorHostResponse::success(Some(EditorHostValue::List(schemas)))
}

pub(in crate::host) fn attachable_components(
    snapshot: &EditorPanelSnapshot,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    let entity = match string_arg(request, "node") {
        Ok(entity) => entity,
        Err(response) => return response,
    };
    let Some(node) = snapshot.nodes.iter().find(|node| node.id == entity) else {
        return missing_node_response(&entity);
    };
    let schemas = snapshot
        .component_descriptors
        .iter()
        .filter(|descriptor| {
            descriptor.classification.authoring
                && !descriptor.classification.hidden
                && !node.components.contains_key(&descriptor.name)
        })
        .map(component_schema_value)
        .collect();
    EditorHostResponse::success(Some(EditorHostValue::List(schemas)))
}

pub(in crate::host) fn attachable_scripts(
    snapshot: &EditorPanelSnapshot,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    let entity = match string_arg(request, "node") {
        Ok(entity) => entity,
        Err(response) => return response,
    };
    let Some(node) = snapshot.nodes.iter().find(|node| node.id == entity) else {
        return missing_node_response(&entity);
    };
    let attached: HashSet<&str> = node.scripts.keys().map(String::as_str).collect();
    let mut names: Vec<String> = snapshot
        .script_behaviors
        .iter()
        .filter(|behavior| !attached.contains(behavior.full_name.as_str()))
        .map(|behavior| behavior.full_name.clone())
        .collect();
    names.sort();
    names.dedup();
    EditorHostResponse::success(Some(EditorHostValue::List(
        names.into_iter().map(EditorHostValue::String).collect(),
    )))
}

pub(in crate::host) fn registered_editors(snapshot: &EditorPanelSnapshot) -> EditorHostResponse {
    EditorHostResponse::success(Some(EditorHostValue::List(
        snapshot
            .inspector_editors
            .iter()
            .cloned()
            .map(inspector_editor_descriptor_value)
            .collect(),
    )))
}

fn missing_node_response(node_id: &str) -> EditorHostResponse {
    EditorHostResponse::error(
        EditorHostErrorKind::State,
        format!("Node '{node_id}' was not found."),
    )
}
