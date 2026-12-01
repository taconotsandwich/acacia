//! What the tool draws and offers for one component.

use acacia_editor_protocol::viewport::ToolShape;

use super::{emitter, fields::Fields, geometry::Pose, handle::Handle, room, source};

/// The wireframe shapes and handles of one component.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Gizmo {
    pub(crate) shapes: Vec<ToolShape>,
    pub(crate) handles: Vec<Handle>,
}

/// The gizmo of `component`. `None` for a component that draws none.
pub(crate) fn of(component: &str, fields: &Fields, pose: Pose) -> Option<Gizmo> {
    match component {
        source::SOURCE => Some(source::source(fields, pose)),
        source::LISTENER => Some(source::listener(pose)),
        room::ROOM => Some(room::room(fields, pose)),
        room::PORTAL => Some(room::portal(fields, pose)),
        emitter::EMITTER => Some(emitter::emitter(fields, pose)),
        _ => None,
    }
}
