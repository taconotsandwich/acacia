pub fn a_release_over_a_compatible_target_drops_on_it_and_then_ends() {
    let (mut world, entity) = input_canvas(DRAG_DOC, 200, 200);
    let source = node_index(&world, entity, "#source");
    let target = node_index(&world, entity, "#target");
    start_drag(&mut world);
    drag_frame(&mut world, [130.0, 30.0], true);

    drag_frame(&mut world, [130.0, 30.0], false);

    let kinds = frame_kinds(&world);
    let drop_at = kinds.iter().position(|kind| *kind == (UIEventId::DragOver, UIEventPhase::End));
    let end_at = kinds.iter().position(|kind| *kind == (UIEventId::Drag, UIEventPhase::End));
    assert!(
        matches!((drop_at, end_at), (Some(drop_at), Some(end_at)) if drop_at < end_at),
        "the drop lands before the drag closes, got {kinds:?}"
    );
    let (node, drop) = drag_action(&world, (UIEventId::DragOver, UIEventPhase::End));
    assert_eq!(node, target, "the drop is addressed to what received it");
    assert_eq!(
        drop.source,
        canvas(&world, entity).identify(source),
        "the drop names what was carried onto it"
    );
    let (node, end) = drag_action(&world, (UIEventId::Drag, UIEventPhase::End));
    assert_eq!(node, source, "the source learns its drag is over");
    assert_eq!(
        end.target.get(),
        Some(canvas(&world, entity).identify(target)),
        "and where it ended up"
    );
}
// -----------------------------------------------------------------------
// Drag and drop.
//
// A press that travels on an element the author marked as a drag source is
// carrying it, not clicking it. These cover when the carry starts, which drop
// targets it enters and leaves, what it drops on, what it carries, and what a
// completed carry costs the click that would otherwise have followed.
// -----------------------------------------------------------------------

/// A canvas holding one drag source, one drop target that accepts the kind it
/// carries, and one that accepts a different kind.
pub(crate) const DRAG_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
#source { position: absolute; left: 0; top: 0; width: 60px; height: 60px; }
#target { position: absolute; left: 100px; top: 0; width: 60px; height: 60px; }
#other { position: absolute; left: 100px; top: 100px; width: 60px; height: 60px; }
</style></head><body><div id="source" acacia-drag="card" value="alpha"></div><div id="target" acacia-drop="note card"></div><div id="other" acacia-drop="file"></div></body></html>"#;

/// Route one frame with the cursor at `position`, holding the primary button or
/// not, publishing into an action frame of its own so a test reads exactly what
/// this frame decided.
pub(crate) fn drag_frame(world: &mut World, position: [f32; 2], held: bool) {
    let buttons: &[&str] = if held { &["LeftButton"] } else { &[] };
    drive_window_pointer(world, position, buttons);
    route_frame(world);
}

/// Press on the drag source and travel far enough to be carrying it, leaving
/// the drag in flight over no target.
pub(crate) fn start_drag(world: &mut World) {
    drag_frame(world, [10.0, 10.0], true);
    drag_frame(world, [40.0, 40.0], true);
}

/// The node and drag state of this frame's first action of `kind`.
pub(crate) fn drag_action(world: &World, kind: (UIEventId, UIEventPhase)) -> (Entity, acacia_ui_api::UIActionDrag) {
    let stream = world.resource::<acacia_events::EngineEventQueue>();
    let actions = stream.current_frame_ui_actions();
    let record = actions
        .iter()
        .find(|record| record.event.what() == kind)
        .unwrap_or_else(|| panic!("{kind:?} should be published, got {:?}", frame_kinds(world)));
    match record.event.payload.data() {
        Ok(UIActionPayloadData::Drag(drag)) => (record.node, drag),
        other => panic!("a drag action must carry drag state, got {other:?}"),
    }
}
