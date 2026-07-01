use super::{
    args::component_type_arg,
    schema::{
        attached_component_descriptors, component_descriptor, component_schema_value,
        missing_component_manifest_response,
    },
};
use crate::host::{
    command_response, string_arg, EditorHost, EditorHostErrorKind, EditorHostRequest,
    EditorHostResponse, EditorHostValue,
};

impl EditorHost {
    pub(super) fn inspector_component_schemas_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let entity = match string_arg(request, "node") {
            Ok(entity) => entity,
            Err(response) => return response,
        };
        let snapshot = self.service.snapshot();
        let Some(node) = snapshot.nodes.iter().find(|node| node.id == entity) else {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Node '{entity}' was not found."),
            );
        };
        let schemas = self
            .service
            .component_manifest()
            .map(|manifest| {
                attached_component_descriptors(node, manifest)
                    .into_iter()
                    .map(component_schema_value)
                    .collect()
            })
            .unwrap_or_default();
        EditorHostResponse::success(Some(EditorHostValue::List(schemas)))
    }

    pub(super) fn inspector_attachable_components_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let entity = match string_arg(request, "node") {
            Ok(entity) => entity,
            Err(response) => return response,
        };
        let snapshot = self.service.snapshot();
        let Some(node) = snapshot.nodes.iter().find(|node| node.id == entity) else {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Node '{entity}' was not found."),
            );
        };
        let schemas = self
            .service
            .component_manifest()
            .map(|manifest| {
                manifest
                    .components
                    .iter()
                    .filter(|descriptor| {
                        descriptor.classification.authoring
                            && !descriptor.classification.hidden
                            && !node.components.contains_key(&descriptor.name)
                    })
                    .map(component_schema_value)
                    .collect()
            })
            .unwrap_or_default();
        EditorHostResponse::success(Some(EditorHostValue::List(schemas)))
    }

    pub(super) fn inspector_attach_component_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let entity = match string_arg(request, "node") {
            Ok(entity) => entity,
            Err(response) => return response,
        };
        let component = match self.inspector_component_name_arg(request) {
            Ok(component) => component,
            Err(response) => return response,
        };
        command_response(
            self.service.attach_component_to_node(&entity, &component),
            None,
        )
    }

    pub(super) fn inspector_remove_component_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let entity = match string_arg(request, "node") {
            Ok(entity) => entity,
            Err(response) => return response,
        };
        let component = match self.inspector_component_name_arg(request) {
            Ok(component) => component,
            Err(response) => return response,
        };
        command_response(
            self.service.remove_component_from_node(&entity, &component),
            None,
        )
    }

    pub(super) fn inspector_component_name_arg(
        &self,
        request: &EditorHostRequest,
    ) -> Result<String, EditorHostResponse> {
        let component = component_type_arg(request)?;
        let Some(manifest) = self.service.component_manifest() else {
            return Err(missing_component_manifest_response());
        };
        component_descriptor(manifest, &component)
            .map(|descriptor| descriptor.name.clone())
            .ok_or_else(|| {
                EditorHostResponse::error(
                    EditorHostErrorKind::State,
                    format!("Component '{component}' is not in the descriptor manifest."),
                )
            })
    }
}
