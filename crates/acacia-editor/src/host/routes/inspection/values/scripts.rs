use super::*;
use acacia_editor_protocol::EditorHostValue;

impl EditorSession {
    pub(super) fn inspector_script_name(&self, component: &str) -> Option<String> {
        self.snapshot()
            .script_behaviors
            .iter()
            .find(|behavior| {
                behavior.is_named(component)
                    || behavior.descriptor.key.as_str() == component
                    || behavior.descriptor.id.to_string() == component
            })
            .map(|behavior| behavior.full_name.clone())
    }

    pub(super) fn inspector_set_script_value(
        &mut self,
        entity: &str,
        script: &str,
        path: &str,
        requested: &EditorHostValue,
    ) -> EditorHostResponse {
        let ty = match self.script_field_type(script, path) {
            Ok(ty) => ty,
            Err(error) => {
                return EditorHostResponse::error(EditorHostErrorKind::State, error.to_string());
            }
        };
        let running = self.is_running_only_node(entity);
        let named = Some(LiveNodeEdit::Scripts);
        if ty.contains_reference() {
            let selected = match property_value_to_reference_type(requested) {
                Ok(selected) => selected,
                Err(message) => {
                    return EditorHostResponse::error(EditorHostErrorKind::InvalidArguments, message);
                }
            };
            if running {
                return command_response(
                    self.edit_running_node_with_editors(entity, named, Some(path), |state| {
                        state.set_node_script_reference_type(entity, script, path, selected)
                    }),
                    None,
                );
            }
            return command_response(
                self.acting_on_game(entity, named, |session| {
                    session.set_node_script_reference_type(entity, script, path, selected)
                }),
                None,
            );
        }
        if is_structured_property_value(requested) {
            if running {
                return command_response(
                    self.edit_running_node_with_editors(entity, named, Some(path), |state| {
                        state.set_node_script_field_with(entity, script, path, |leaf_ty| {
                            property_value_to_field_value(leaf_ty, requested, script, path)
                        })
                    }),
                    None,
                );
            }
            return command_response(
                self.acting_on_game(entity, named, |session| {
                    session.set_node_script_field_with(entity, script, path, |leaf_ty| {
                        property_value_to_field_value(leaf_ty, requested, script, path)
                    })
                }),
                None,
            );
        }
        let value = match property_value_to_edit_string(requested) {
            Ok(value) => value,
            Err(message) => {
                return EditorHostResponse::error(EditorHostErrorKind::InvalidArguments, message);
            }
        };
        if running {
            return command_response(
                self.edit_running_node_with_editors(entity, named, Some(path), |state| {
                    state.set_node_script_field(entity, script, path, &value)
                }),
                None,
            );
        }
        command_response(
            self.acting_on_game(entity, named, |session| {
                session.set_node_script_field(entity, script, path, &value)
            }),
            None,
        )
    }
}
