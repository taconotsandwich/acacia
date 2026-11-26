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
const DRAG_DOC: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
#source { position: absolute; left: 0; top: 0; width: 60px; height: 60px; }
#target { position: absolute; left: 100px; top: 0; width: 60px; height: 60px; }
#other { position: absolute; left: 100px; top: 100px; width: 60px; height: 60px; }
</style></head><body><div id="source" data-drag="card" value="alpha"></div><div id="target" data-drop="note card"></div><div id="other" data-drop="file"></div></body></html>"#;

/// The same canvas with the drag source inside a control, so a test can make
/// the source stop accepting input while it is being carried.
const HELD_DRAG_DOC: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
#holder { position: absolute; left: 0; top: 0; width: 60px; height: 60px; }
#source { position: absolute; left: 0; top: 0; width: 60px; height: 60px; }
#target { position: absolute; left: 100px; top: 0; width: 60px; height: 60px; }
</style></head><body><button id="holder"><div id="source" data-drag="card"></div></button><div id="target" data-drop="card"></div></body></html>"#;

/// Route one frame with the cursor at `position`, holding the primary button or
/// not, publishing into an action frame of its own so a test reads exactly what
/// this frame decided.
fn drag_frame(world: &mut World, position: [f32; 2], held: bool) {
    let buttons: &[&str] = if held { &["LeftButton"] } else { &[] };
    drive_window_pointer(world, position, buttons);
    route_frame(world);
}

/// Press on the drag source and travel far enough to be carrying it, leaving
/// the drag in flight over no target.
fn start_drag(world: &mut World) {
    drag_frame(world, [10.0, 10.0], true);
    drag_frame(world, [40.0, 40.0], true);
}

/// The node and drag state of this frame's first action of `kind`.
fn drag_action(world: &World, kind: (UiEventId, UiEventPhase)) -> (u32, acacia_ui_api::UiActionDrag) {
    let stream = world.resource::<UiActionStream>();
    let record = stream
        .current_frame_actions()
        .iter()
        .find(|record| record.event.what() == kind)
        .unwrap_or_else(|| panic!("{kind:?} should be published, got {:?}", frame_kinds(world)));
    match record.event.payload.data() {
        Ok(UiActionPayloadData::Drag(drag)) => (record.node, drag),
        other => panic!("a drag action must carry drag state, got {other:?}"),
    }
}

/// The text one drag action carries, read the way a language surface reads it:
/// out of a batch message that owns its own bytes.
fn dragged_text(world: &World, kind: (UiEventId, UiEventPhase)) -> Option<String> {
    let bytes = world
        .resource::<UiActionStream>()
        .read(acacia_ui_api::UiActionCursor::new(0), None)
        .expect("the retained stream reads");
    let message = acacia_ui_api::UiMessage::parse(&bytes).expect("the batch parses");
    let batch = message
        .root::<acacia_ui_api::UiActionBatch>()
        .expect("the root decodes as an action batch");
    let events = message.list(batch.events).expect("the events decode");
    let event = events
        .iter()
        .find(|event| event.what() == kind)
        .unwrap_or_else(|| panic!("{kind:?} should be published"));
    let drag = match event.payload.data().expect("the payload decodes") {
        UiActionPayloadData::Drag(drag) => drag,
        other => panic!("a drag action must carry drag state, got {other:?}"),
    };
    match drag.value.data().expect("the dragged value decodes") {
        acacia_ui_api::UiValueData::None => None,
        acacia_ui_api::UiValueData::Text(text) => {
            Some(message.string(text).expect("the text decodes").to_owned())
        }
        other => panic!("a dragged value is text or nothing, got {other:?}"),
    }
}

#[test]
fn a_press_that_travels_on_a_drag_source_starts_carrying_it() {
    let (mut world, entity) = input_canvas(DRAG_DOC, 200, 200);
    let source = node_index(&world, entity, "#source");

    drag_frame(&mut world, [10.0, 10.0], true);
    assert!(
        !frame_kinds(&world).contains(&(UiEventId::Drag, UiEventPhase::Start)),
        "a press that has not travelled is still a press"
    );

    drag_frame(&mut world, [40.0, 40.0], true);

    let (node, drag) = drag_action(&world, (UiEventId::Drag, UiEventPhase::Start));
    assert_eq!(
        node, source,
        "the drag is addressed to the element it lifts"
    );
    assert_eq!(
        drag.source,
        canvas(&world, entity).identify(source),
        "the payload names the element being carried"
    );
    assert_eq!(
        drag.target.get(),
        None,
        "a drag that has entered nothing is over no target"
    );
    assert!(
        !frame_kinds(&world).contains(&(UiEventId::Drag, UiEventPhase::Update)),
        "the travel that recognized the drag is the threshold, not movement to follow"
    );
}

#[test]
fn a_press_that_lifts_before_the_threshold_never_carried_anything() {
    let (mut world, entity) = input_canvas(DRAG_DOC, 200, 200);
    let source = node_index(&world, entity, "#source");

    drag_frame(&mut world, [10.0, 10.0], true);
    drag_frame(&mut world, [12.0, 11.0], false);

    let kinds = frame_kinds(&world);
    assert!(
        !kinds.contains(&(UiEventId::Drag, UiEventPhase::Start)) && !kinds.contains(&(UiEventId::Drag, UiEventPhase::End)),
        "a press inside the threshold is a click, not a drag, got {kinds:?}"
    );
    let (node, _) = action_for(&world, (UiEventId::Click, UiEventPhase::End));
    assert_eq!(node, source, "the press it was still clicks");
}

#[test]
fn a_press_on_a_plain_element_carries_nothing() {
    let (mut world, _entity) = input_canvas(DRAG_DOC, 200, 200);

    drag_frame(&mut world, [130.0, 30.0], true);
    drag_frame(&mut world, [130.0, 50.0], true);

    assert!(
        !frame_kinds(&world).contains(&(UiEventId::Drag, UiEventPhase::Start)),
        "only an element the author marked as a source is carried"
    );
}

#[test]
fn a_drag_in_flight_follows_the_pointer() {
    let (mut world, entity) = input_canvas(DRAG_DOC, 200, 200);
    let source = node_index(&world, entity, "#source");
    start_drag(&mut world);

    drag_frame(&mut world, [50.0, 40.0], true);

    let (node, drag) = drag_action(&world, (UiEventId::Drag, UiEventPhase::Update));
    assert_eq!(
        node, source,
        "movement is reported to the source it carries"
    );
    assert_eq!(
        [drag.facts.delta_x, drag.facts.delta_y],
        [10.0, 0.0],
        "the drag carries the movement of the frame that published it"
    );
}

#[test]
fn a_drag_enters_and_leaves_the_targets_that_accept_it() {
    let (mut world, entity) = input_canvas(DRAG_DOC, 200, 200);
    let source = node_index(&world, entity, "#source");
    let target = node_index(&world, entity, "#target");
    start_drag(&mut world);

    drag_frame(&mut world, [130.0, 30.0], true);

    let (node, drag) = drag_action(&world, (UiEventId::DragOver, UiEventPhase::Start));
    assert_eq!(node, target, "the target it crossed into hears the entry");
    assert_eq!(
        drag.source,
        canvas(&world, entity).identify(source),
        "an entry still names what is being carried"
    );
    assert_eq!(
        drag.target.get(),
        Some(canvas(&world, entity).identify(target)),
        "and the target it is over"
    );

    drag_frame(&mut world, [30.0, 130.0], true);

    let kinds = frame_kinds(&world);
    let (node, _) = drag_action(&world, (UiEventId::DragOver, UiEventPhase::Cancel));
    assert_eq!(node, target, "the target it left hears the exit");
    assert!(
        !kinds.contains(&(UiEventId::DragOver, UiEventPhase::Start)),
        "a drag over nothing enters nothing, got {kinds:?}"
    );
}

#[test]
fn a_target_that_does_not_accept_the_kind_is_never_entered() {
    let (mut world, _entity) = input_canvas(DRAG_DOC, 200, 200);
    start_drag(&mut world);

    drag_frame(&mut world, [130.0, 130.0], true);

    let kinds = frame_kinds(&world);
    assert!(
        !kinds.contains(&(UiEventId::DragOver, UiEventPhase::Start)),
        "an element accepts what it said it accepts and nothing else, got {kinds:?}"
    );
}

#[test]
pub(in crate::systems) fn a_release_over_a_compatible_target_drops_on_it_and_then_ends() {
    let (mut world, entity) = input_canvas(DRAG_DOC, 200, 200);
    let source = node_index(&world, entity, "#source");
    let target = node_index(&world, entity, "#target");
    start_drag(&mut world);
    drag_frame(&mut world, [130.0, 30.0], true);

    drag_frame(&mut world, [130.0, 30.0], false);

    let kinds = frame_kinds(&world);
    let drop_at = kinds.iter().position(|kind| *kind == (UiEventId::DragOver, UiEventPhase::End));
    let end_at = kinds.iter().position(|kind| *kind == (UiEventId::Drag, UiEventPhase::End));
    assert!(
        matches!((drop_at, end_at), (Some(drop_at), Some(end_at)) if drop_at < end_at),
        "the drop lands before the drag closes, got {kinds:?}"
    );
    let (node, drop) = drag_action(&world, (UiEventId::DragOver, UiEventPhase::End));
    assert_eq!(node, target, "the drop is addressed to what received it");
    assert_eq!(
        drop.source,
        canvas(&world, entity).identify(source),
        "the drop names what was carried onto it"
    );
    let (node, end) = drag_action(&world, (UiEventId::Drag, UiEventPhase::End));
    assert_eq!(node, source, "the source learns its drag is over");
    assert_eq!(
        end.target.get(),
        Some(canvas(&world, entity).identify(target)),
        "and where it ended up"
    );
}

#[test]
fn a_release_over_nothing_ends_the_drag_without_dropping() {
    let (mut world, entity) = input_canvas(DRAG_DOC, 200, 200);
    let source = node_index(&world, entity, "#source");
    start_drag(&mut world);

    drag_frame(&mut world, [30.0, 130.0], false);

    let kinds = frame_kinds(&world);
    assert!(
        !kinds.contains(&(UiEventId::DragOver, UiEventPhase::End)),
        "a drag let go over nothing drops on nothing, got {kinds:?}"
    );
    let (node, end) = drag_action(&world, (UiEventId::Drag, UiEventPhase::End));
    assert_eq!(node, source, "the source still learns the drag is over");
    assert_eq!(end.target.get(), None, "it ended over no target");
}

#[test]
fn a_completed_drag_is_not_also_a_click() {
    let (mut world, _entity) = input_canvas(DRAG_DOC, 200, 200);

    drag_frame(&mut world, [10.0, 10.0], true);
    drag_frame(&mut world, [40.0, 40.0], true);
    drag_frame(&mut world, [40.0, 40.0], false);

    let kinds = frame_kinds(&world);
    assert!(
        kinds.contains(&(UiEventId::Drag, UiEventPhase::End)),
        "the drag completes on the element it started on, got {kinds:?}"
    );
    assert!(
        !kinds.contains(&(UiEventId::Click, UiEventPhase::End)),
        "a pointer that carried something did not click what it let go of, got {kinds:?}"
    );
    assert!(
        kinds.contains(&(UiEventId::Press, UiEventPhase::End)),
        "the release itself is still reported, got {kinds:?}"
    );
}

#[test]
fn a_drag_carries_the_value_its_source_holds() {
    let (mut world, _entity) = input_canvas(DRAG_DOC, 200, 200);
    start_drag(&mut world);

    assert_eq!(
        dragged_text(&world, (UiEventId::Drag, UiEventPhase::Start)).as_deref(),
        Some("alpha"),
        "the drag carries the value the author put on the source"
    );

    drag_frame(&mut world, [130.0, 30.0], true);
    drag_frame(&mut world, [130.0, 30.0], false);

    assert_eq!(
        dragged_text(&world, (UiEventId::DragOver, UiEventPhase::End)).as_deref(),
        Some("alpha"),
        "and the drop it lands on receives the same value"
    );
}

#[test]
fn a_source_holding_no_value_carries_none() {
    let (mut world, _entity) = input_canvas(HELD_DRAG_DOC, 200, 200);
    start_drag(&mut world);

    assert_eq!(
        dragged_text(&world, (UiEventId::Drag, UiEventPhase::Start)),
        None,
        "a source with nothing to carry carries nothing, not something invented"
    );
}

#[test]
fn a_source_that_stops_accepting_input_cancels_the_drag_it_started() {
    let (mut world, entity) = input_canvas(HELD_DRAG_DOC, 200, 200);
    let source = node_index(&world, entity, "#source");
    let holder = node_index(&world, entity, "#holder");
    let target = node_index(&world, entity, "#target");
    start_drag(&mut world);
    drag_frame(&mut world, [130.0, 30.0], true);

    world
        .resource_mut::<UiDocumentStore>()
        .get_mut(entity)
        .unwrap()
        .set_value_at(holder, "disabled", "true");
    drag_frame(&mut world, [130.0, 30.0], true);

    let kinds = frame_kinds(&world);
    let leave_at = kinds
        .iter()
        .position(|kind| *kind == (UiEventId::DragOver, UiEventPhase::Cancel));
    let cancel_at = kinds
        .iter()
        .position(|kind| *kind == (UiEventId::Drag, UiEventPhase::Cancel));
    assert!(
        matches!((leave_at, cancel_at), (Some(leave_at), Some(cancel_at)) if leave_at < cancel_at),
        "the target learns the drag left before the source learns it is off, got {kinds:?}"
    );
    let (node, _) = drag_action(&world, (UiEventId::DragOver, UiEventPhase::Cancel));
    assert_eq!(node, target, "the target it was over hears the exit");
    let (node, cancel) = drag_action(&world, (UiEventId::Drag, UiEventPhase::Cancel));
    assert_eq!(node, source, "the source hears the cancel");
    assert_eq!(
        cancel.target.get(),
        Some(canvas(&world, entity).identify(target)),
        "the cancel still names what it was over when it gave up"
    );

    drag_frame(&mut world, [130.0, 30.0], false);
    assert!(
        !frame_kinds(&world).contains(&(UiEventId::DragOver, UiEventPhase::End)),
        "a cancelled drag drops nothing when the pointer finally lifts"
    );
}

#[test]
fn a_canvas_follows_one_drag_at_a_time() {
    let (mut world, entity) = input_canvas(DRAG_DOC, 200, 200);
    let source = node_index(&world, entity, "#source");
    start_drag(&mut world);

    // A touch contact landing on the same source while the cursor is already
    // carrying it. The window keeps reporting the held cursor either way.
    drive_contacts(&mut world, &[(1, [10.0, 10.0], true)]);
    route_frame(&mut world);
    drive_contacts(&mut world, &[(1, [40.0, 40.0], true)]);
    route_frame(&mut world);

    assert!(
        !frame_kinds(&world).contains(&(UiEventId::Drag, UiEventPhase::Start)),
        "a second pointer does not open a second drag on the same canvas"
    );
    drag_frame(&mut world, [50.0, 40.0], true);
    let (node, _) = drag_action(&world, (UiEventId::Drag, UiEventPhase::Update));
    assert_eq!(
        node, source,
        "the drag in flight keeps following its source"
    );
}
