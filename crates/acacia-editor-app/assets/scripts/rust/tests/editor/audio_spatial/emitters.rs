//! A multi-position emitter's gizmo against its Inspector rows, and its fields
//! read back by the runtime's own descriptor.

use acacia_editor::state::ComponentArrayOp;

use super::*;

const EMITTER: &str = "MultiPositionEmitter";
const POSITIONS: &str = "Positions";
const MODE: &str = "Mode";
const AT: Vec3 = [1.0, 0.0, 0.0];

/// Two alike emitters: the gizmo works on the first and the rows on the second.
fn world(session: &mut EditorSession) {
    for name in ["gizmo", "typed"] {
        place(session, name, EMITTER, AT, &[]);
    }
}

impl Spatial {
    fn insert_position(&self, value: [&str; 3]) {
        let stamp = self.row(EMITTER, POSITIONS).stamp;
        let edited = self.session(move |session| {
            session
                .edit_inspector_field(&stamp, InspectorFieldEdit::Array(ComponentArrayOp::Insert))
        });
        assert!(edited.is_success(), "{edited:?}");
        let last = self.snapshot_positions_len() - 1;
        for (channel, value) in value.into_iter().enumerate() {
            self.type_channel(EMITTER, &format!("{POSITIONS}[{last}]"), channel, value);
        }
    }

    /// How many positions the selected node's rows list.
    fn snapshot_positions_len(&self) -> usize {
        let snapshot = self.snapshot();
        let panel = InspectorPanel::from_snapshot(
            &snapshot,
            &AssetStructurePanel::from_snapshot(&snapshot),
        );
        let prefix = format!("{POSITIONS}[");
        panel
            .rows
            .iter()
            .filter(|row| row.component == EMITTER && row.field_key.starts_with(&prefix))
            .count()
    }
}

/// Both emitters, without the position a new one starts with.
fn emptied() -> Spatial {
    let spatial = Spatial::open(world);
    for name in ["typed", "gizmo"] {
        spatial.select(&spatial.node(name));
        let stamp = spatial.row(EMITTER, POSITIONS).stamp;
        let edited = spatial.session(move |session| {
            session.edit_inspector_field(
                &stamp,
                InspectorFieldEdit::Array(ComponentArrayOp::Remove(0)),
            )
        });
        assert!(edited.is_success(), "{edited:?}");
    }
    spatial
}

/// Both emitters, each given the same two positions through its rows.
fn two_positions() -> Spatial {
    let spatial = emptied();
    for name in ["typed", "gizmo"] {
        spatial.select(&spatial.node(name));
        spatial.insert_position(["0", "2", "0"]);
        spatial.insert_position(["0", "0", "3"]);
    }
    spatial
}

#[test]
fn a_position_added_in_a_row_gets_a_line_and_a_handle() {
    let _turn = managed_session_turn();
    let spatial = emptied();
    let gizmo = spatial.node("gizmo");
    spatial.select(&gizmo);
    assert!(spatial.drawn().is_empty(), "no list, nothing to drag");

    spatial.insert_position(["0", "2", "0"]);
    let lines = spatial.drawn();
    assert!(
        lines
            .iter()
            .any(|line| distance(line.from, AT) < 1e-3 && distance(line.to, [1.0, 2.0, 0.0]) < 1e-3),
        "{lines:?}"
    );
    spatial.stop();
}

#[test]
fn a_positions_gizmo_and_row_give_the_same_value() {
    let _turn = managed_session_turn();
    let spatial = two_positions();
    let second = format!("{POSITIONS}[1]");
    let handle = [1.0, 0.0, 3.0];
    let target = [1.0, 4.0, 3.0];
    let [gizmo, typed] = ["gizmo", "typed"].map(|name| spatial.node(name));
    let dragged = spatial.gesture_matches_typing(
        EMITTER,
        &second,
        [gizmo.as_str(), typed.as_str()],
        along_z(handle),
        along_z(target),
    );
    assert_eq!(
        [dragged.value_x, dragged.value_y, dragged.value_z],
        ["0.000", "4.000", "3.000"].map(str::to_owned),
        "the value is local to the node"
    );
    spatial.stop();
}

#[test]
fn a_drag_previews_the_position_and_leaves_the_others() {
    let _turn = managed_session_turn();
    let spatial = two_positions();
    spatial.select(&spatial.node("gizmo"));
    spatial.pointer(WorldPointerPhase::Down, along_z([1.0, 0.0, 3.0]));
    spatial.pointer(WorldPointerPhase::Move, along_z([1.0, 4.0, 3.0]));
    let lines = spatial.drawn();
    let reaches = |to: Vec3| {
        lines
            .iter()
            .any(|line| distance(line.from, AT) < 1e-3 && distance(line.to, to) < 1e-3)
    };
    assert!(reaches([1.0, 4.0, 3.0]), "the dragged one: {lines:?}");
    assert!(reaches([1.0, 2.0, 0.0]), "the other one: {lines:?}");
    assert!(!reaches([1.0, 0.0, 3.0]), "not where it was: {lines:?}");
    spatial.pointer(WorldPointerPhase::Up, along_z([1.0, 4.0, 3.0]));
    spatial.stop();
}

#[test]
fn positions_and_mode_reach_the_runtime_as_authored() {
    use acacia_audio_editor::audio::{MultiPositionEmitter, MultiPositionMode};

    let _turn = managed_session_turn();
    let spatial = two_positions();
    let gizmo = spatial.node("gizmo");
    spatial.select(&gizmo);
    spatial.type_value(EMITTER, MODE, "MultiSource");
    assert_eq!(spatial.row(EMITTER, MODE).value, "MultiSource");

    let stored = spatial.session({
        let gizmo = gizmo.clone();
        move |session| {
            let snapshot = session.snapshot();
            let node = snapshot.nodes.iter().find(|node| node.id == gizmo).unwrap();
            node.components[EMITTER].clone()
        }
    });
    let decoded =
        <MultiPositionEmitter as acacia_node::NodeComponent>::decode_component(&stored).unwrap();
    assert_eq!(decoded.mode, MultiPositionMode::MultiSource);
    let positions: Vec<Vec3> = decoded.positions.iter().map(|at| at.to_array()).collect();
    assert_eq!(positions, [[0.0, 2.0, 0.0], [0.0, 0.0, 3.0]]);
    assert!(decoded.validate().is_ok());

    spatial.undo();
    assert_eq!(spatial.row(EMITTER, MODE).value, "SingleSource");
    spatial.stop();
}
