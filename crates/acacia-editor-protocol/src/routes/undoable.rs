use super::{RouteKind, RouteSpec, api};

/// The mutating routes one undo takes back whole. Only these, and queries, may
/// run inside an atomic batch, whose rollback is that undo. A route belongs here
/// only when everything it changes is journaled: selection, which undo leaves
/// alone, and anything reaching past the project, do not.
const UNDOABLE: &[&str] = &[
    api::WORLD_WORLD_NODES_RENAME,
    api::WORLD_WORLD_NODES_CREATE_NODE,
    api::WORLD_WORLD_NODES_DUPLICATE,
    api::WORLD_WORLD_NODES_DELETE,
    api::WORLD_WORLD_NODES_REPARENT,
    api::WORLD_WORLD_NODES_REORDER,
    api::WORLD_WORLD_NODES_SET_ENABLED,
    api::WORLD_WORLD_NODES_SET_TRANSFORM2_D,
    api::WORLD_WORLD_NODES_SET_TRANSFORM3_D,
    api::WORLD_NODE_ASSETS_INSTANTIATE,
    api::WORLD_WORLD_INSPECTOR_SET_COMPONENT_FIELD,
    api::WORLD_WORLD_INSPECTOR_SET_SCRIPT_FIELD,
    api::INSPECTION_INSPECTOR_ATTACH_COMPONENT,
    api::INSPECTION_INSPECTOR_REMOVE_COMPONENT,
    api::INSPECTION_INSPECTOR_ATTACH_SCRIPT,
    api::INSPECTION_INSPECTOR_DETACH_SCRIPT,
    api::INSPECTION_INSPECTOR_SET_SECTION_ENABLED,
    api::INSPECTION_INSPECTOR_SET_VALUE,
    api::INSPECTION_INSPECTOR_ARRAY_EDIT,
    api::INSPECTION_INSPECTOR_RESET_COMPONENT,
    api::INSPECTION_INSPECTOR_REVERT_PROPERTY,
    api::INSPECTION_INSPECTOR_REVERT_ALL,
    api::ASSETS_EDITOR_ASSETS_SET_FIELD,
    api::ASSETS_EDITOR_ASSETS_WRITE_BYTES,
    api::ASSETS_EDITOR_ASSETS_EDIT_FIELDS,
    api::ASSETS_NODE_ASSETS_SET_NODE_FIELD,
    api::ASSETS_CSS_ASSETS_SET_STYLESHEET_FIELD,
    api::UI_UI_DOCUMENTS_SET_ELEMENT_FIELD,
    api::UI_UI_DOCUMENTS_SET_STYLESHEET_FIELD,
    api::UI_UI_DOCUMENTS_SET_STYLE_PROPERTY,
    api::UI_UI_DOCUMENTS_INSERT_ELEMENT_TEMPLATE,
    api::UI_UI_DOCUMENTS_PREPARE_AUTHORING_IDS,
    api::UNDO_EDITOR_UNDO_EXECUTE,
    api::UNDO_EDITOR_UNDO_RECORD,
    api::UNDO_EDITOR_UNDO_BEGIN_OPERATION_SCOPE,
    api::UNDO_EDITOR_UNDO_END_OPERATION_SCOPE,
];

impl RouteSpec {
    /// Whether an undo takes back all this route does, which a query trivially
    /// meets by doing nothing.
    pub fn rolls_back(&self) -> bool {
        self.kind == RouteKind::Query || UNDOABLE.contains(&self.api)
    }
}
