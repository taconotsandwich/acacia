use super::{RouteKind, RouteSpec, api};
use acacia_scripting_tools::RouteScope;

/// The mutating routes one undo takes back whole. Only these, and the session's
/// queries, may run inside an atomic batch, whose rollback is that undo. A
/// route belongs here only when everything it changes is journaled: selection,
/// which undo leaves alone, and anything reaching past the project, do not.
const UNDOABLE: &[&str] = &[
    api::EDITOR_SESSION_WORLD_NODES_RENAME,
    api::EDITOR_SESSION_WORLD_NODES_CREATE_NODE,
    api::EDITOR_SESSION_WORLD_NODES_DUPLICATE,
    api::EDITOR_SESSION_WORLD_NODES_DELETE,
    api::EDITOR_SESSION_WORLD_NODES_REPARENT,
    api::EDITOR_SESSION_WORLD_NODES_REORDER,
    api::EDITOR_SESSION_WORLD_NODES_SET_ENABLED,
    api::EDITOR_SESSION_WORLD_NODES_SET_TRANSFORM2D,
    api::EDITOR_SESSION_WORLD_NODES_SET_TRANSFORM3D,
    api::EDITOR_SESSION_NODE_ASSETS_INSTANTIATE,
    api::EDITOR_SESSION_NODE_ASSETS_CREATE_NODE_ASSET,
    api::EDITOR_SESSION_WORLD_INSPECTOR_SET_COMPONENT_FIELD,
    api::EDITOR_SESSION_WORLD_INSPECTOR_SET_SCRIPT_FIELD,
    api::EDITOR_SESSION_INSPECTOR_ATTACH_COMPONENT,
    api::EDITOR_SESSION_INSPECTOR_REMOVE_COMPONENT,
    api::EDITOR_SESSION_INSPECTOR_ATTACH_SCRIPT,
    api::EDITOR_SESSION_INSPECTOR_DETACH_SCRIPT,
    api::EDITOR_SESSION_INSPECTOR_SET_SECTION_ENABLED,
    api::EDITOR_SESSION_INSPECTOR_SET_VALUE,
    api::EDITOR_SESSION_INSPECTOR_ARRAY_EDIT,
    api::EDITOR_SESSION_INSPECTOR_RESET_COMPONENT,
    api::EDITOR_SESSION_INSPECTOR_REVERT_PROPERTY,
    api::EDITOR_SESSION_INSPECTOR_REVERT_ALL,
    api::EDITOR_SESSION_ASSETS_SET_FIELD,
    api::EDITOR_SESSION_ASSETS_WRITE_BYTES,
    api::EDITOR_SESSION_ASSETS_EDIT_FIELDS,
    api::EDITOR_SESSION_NODE_ASSETS_SET_NODE_FIELD,
    api::EDITOR_SESSION_UNDO_EXECUTE,
    api::EDITOR_SESSION_UNDO_RECORD,
    api::EDITOR_SESSION_UNDO_BEGIN_OPERATION_SCOPE,
    api::EDITOR_SESSION_UNDO_END_OPERATION_SCOPE,
    api::EDITOR_SESSION_UNDO_ABORT_OPERATION_SCOPE,
];

pub struct UndoableRoutes(pub &'static [&'static str]);

impl RouteSpec {
    /// Whether an undo takes back all this route does, which a query trivially
    /// meets by doing nothing. The undo history belongs to the session, so a
    /// route of any other scope never does.
    pub fn rolls_back(&self) -> bool {
        self.scope == RouteScope::Session
            && (self.kind == RouteKind::Query
                || UNDOABLE.contains(&self.api)
                || crate::editor_registry()
                    .entries::<UndoableRoutes>()
                    .iter()
                    .any(|routes| routes.0.contains(&self.api)))
    }
}

#[cfg(test)]
#[path = "../tests/undoable.rs"]
mod tests;
