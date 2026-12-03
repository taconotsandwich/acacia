//! What the tool draws and offers for one component.

use acacia_editor_protocol::viewport::ToolShape;

#[cfg(test)]
use super::geometry::Pose;
use super::{
    emitter,
    fields::Fields,
    geometry::WorldPose,
    handle::Handle,
    room::{self, ZoneAttachment},
    source,
};

/// The wireframe shapes and handles of one component.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Gizmo {
    pub(crate) shapes: Vec<ToolShape>,
    pub(crate) handles: Vec<Handle>,
}

/// The gizmo of `component`. `None` for a component that draws none.
#[cfg(test)]
pub(crate) fn of(component: &str, fields: &Fields, pose: Pose) -> Option<Gizmo> {
    of_with_zone(component, fields, None, pose)
}

/// The gizmo of `component` with optional co-located `Zone3D` fields.
#[cfg(test)]
pub(crate) fn of_with_zone(component: &str, fields: &Fields, zone: Option<&Fields>, pose: Pose) -> Option<Gizmo> {
    of_world(
        component,
        fields,
        ZoneAttachment {
            zone_2d: None,
            zone_3d: zone.map(|entry| (entry, true)),
        },
        WorldPose::ThreeD(pose),
    )
}

/// The gizmo of `component` in either a 2D or 3D world pose with co-located `Zone2D`/`Zone3D`.
pub(crate) fn of_world(component: &str, fields: &Fields, zones: ZoneAttachment<'_>, pose: WorldPose) -> Option<Gizmo> {
    match (component, pose) {
        (source::SOURCE, WorldPose::ThreeD(pose3d)) => Some(source::source(fields, pose3d)),
        (source::SOURCE_2D, WorldPose::TwoD(pose2d)) => Some(source::source_2d(fields, pose2d)),
        (source::LISTENER, WorldPose::ThreeD(pose3d)) => Some(source::listener(pose3d)),
        (source::LISTENER_2D, WorldPose::TwoD(pose2d)) => Some(source::listener_2d(pose2d)),
        (room::ROOM, _) => Some(room::room_for(zones, pose)),
        (room::PORTAL, _) => Some(room::portal_for(fields, zones, pose)),
        (emitter::EMITTER, WorldPose::ThreeD(pose3d)) => Some(emitter::emitter(fields, pose3d)),
        (emitter::EMITTER, WorldPose::TwoD(pose2d)) => Some(emitter::emitter(fields, pose2d.to_3d())),
        _ => None,
    }
}
