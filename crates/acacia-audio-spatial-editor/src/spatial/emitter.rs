//! The gizmo of a multi-position emitter: the places its one voice sounds from.

use acacia_editor_protocol::viewport::ToolShape;

use super::{
    fields::Fields,
    geometry::{Color, Pose},
    gizmo::Gizmo,
    handle::{Drag, Handle},
};

pub(crate) const EMITTER: &str = "acacia.audio.MultiPositionEmitter";

const POSITIONS: &str = "Positions";
const LINE_COLOR: Color = [0.4, 0.8, 1.0, 1.0];

/// A line from the node to each position and a handle on it. An emitter with
/// no list sounds from its node, and has nothing to drag until a row adds one.
pub(crate) fn emitter(fields: &Fields, pose: Pose) -> Gizmo {
    let mut gizmo = Gizmo::default();
    for (index, position) in fields.vectors(POSITIONS).into_iter().enumerate() {
        let at = pose.point(position);
        gizmo.shapes.push(ToolShape::Line {
            from: pose.position.to_array(),
            to: at.to_array(),
            color: LINE_COLOR,
            overlay: true,
        });
        gizmo.handles.push(Handle {
            component: EMITTER,
            path: format!("{POSITIONS}[{index}]"),
            at,
            drag: Drag::Point { at, pose },
        });
    }
    gizmo
}
