

/// The same canvas with the drag source inside a control, so a test can make
/// the source stop accepting input while it is being carried.
const HELD_DRAG_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
#holder { position: absolute; left: 0; top: 0; width: 60px; height: 60px; }
#source { position: absolute; left: 0; top: 0; width: 60px; height: 60px; }
#target { position: absolute; left: 100px; top: 0; width: 60px; height: 60px; }
</style></head><body><button id="holder"><div id="source" acacia-drag="card"></div></button><div id="target" acacia-drop="card"></div></body></html>"#;

/// The text one drag action carries, read the way a language surface reads it:
/// out of a batch message that owns its own bytes.
fn dragged_text(world: &World, kind: (UIEventId, UIEventPhase)) -> Option<String> {
    let bytes = world
        .resource::<acacia_events::EngineEventQueue>()
        .read_ui_actions(acacia_ui_api::UIActionCursor::new(0), None)
        .expect("the retained stream reads");
    let message = acacia_ui_api::UIMessage::parse(&bytes).expect("the batch parses");
    let batch = message
        .root::<acacia_ui_api::UIActionBatch>()
        .expect("the root decodes as an action batch");
    let events = message.list(batch.events).expect("the events decode");
    let event = events
        .iter()
        .find(|event| event.what() == kind)
        .unwrap_or_else(|| panic!("{kind:?} should be published"));
    let drag = match event.payload.data().expect("the payload decodes") {
        UIActionPayloadData::Drag(drag) => drag,
        other => panic!("a drag action must carry drag state, got {other:?}"),
    };
    match drag.value.data().expect("the dragged value decodes") {
        acacia_ui_api::UIValueData::None => None,
        acacia_ui_api::UIValueData::Text(text) => {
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
        !frame_kinds(&world).contains(&(UIEventId::Drag, UIEventPhase::Start)),
        "a press that has not travelled is still a press"
    );

    drag_frame(&mut world, [40.0, 40.0], true);

    let (node, drag) = drag_action(&world, (UIEventId::Drag, UIEventPhase::Start));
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
        !frame_kinds(&world).contains(&(UIEventId::Drag, UIEventPhase::Update)),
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
        !kinds.contains(&(UIEventId::Drag, UIEventPhase::Start)) && !kinds.contains(&(UIEventId::Drag, UIEventPhase::End)),
        "a press inside the threshold is a click, not a drag, got {kinds:?}"
    );
    let (node, _) = action_for(&world, (UIEventId::Click, UIEventPhase::End));
    assert_eq!(node, source, "the press it was still clicks");
}

#[test]
fn a_press_on_a_plain_element_carries_nothing() {
    let (mut world, _entity) = input_canvas(DRAG_DOC, 200, 200);

    drag_frame(&mut world, [130.0, 30.0], true);
    drag_frame(&mut world, [130.0, 50.0], true);

    assert!(
        !frame_kinds(&world).contains(&(UIEventId::Drag, UIEventPhase::Start)),
        "only an element the author marked as a source is carried"
    );
}

#[test]
fn a_drag_in_flight_follows_the_pointer() {
    let (mut world, entity) = input_canvas(DRAG_DOC, 200, 200);
    let source = node_index(&world, entity, "#source");
    start_drag(&mut world);

    drag_frame(&mut world, [50.0, 40.0], true);

    let (node, drag) = drag_action(&world, (UIEventId::Drag, UIEventPhase::Update));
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

    let (node, drag) = drag_action(&world, (UIEventId::DragOver, UIEventPhase::Start));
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
    let (node, _) = drag_action(&world, (UIEventId::DragOver, UIEventPhase::Cancel));
    assert_eq!(node, target, "the target it left hears the exit");
    assert!(
        !kinds.contains(&(UIEventId::DragOver, UIEventPhase::Start)),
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
        !kinds.contains(&(UIEventId::DragOver, UIEventPhase::Start)),
        "an element accepts what it said it accepts and nothing else, got {kinds:?}"
    );
}

#[test]
fn a_drop_list_splits_on_ascii_whitespace_only() {
    for (accepts, entered) in [("note&#12;card", true), ("note&nbsp;card", false)] {
        let markup = DRAG_DOC.replace(r#"acacia-drop="note card""#, &format!(r#"acacia-drop="{accepts}""#));
        let (mut world, _entity) = input_canvas(&markup, 200, 200);
        start_drag(&mut world);

        drag_frame(&mut world, [130.0, 30.0], true);

        let kinds = frame_kinds(&world);
        assert_eq!(
            kinds.contains(&(UIEventId::DragOver, UIEventPhase::Start)),
            entered,
            "{accepts} names the kind the source carries: {kinds:?}"
        );
    }
}

#[test]
pub(crate) fn a_release_over_a_compatible_target_drops_on_it_and_then_ends() {
    crate::test_support::a_release_over_a_compatible_target_drops_on_it_and_then_ends();
}

#[test]
fn a_release_over_nothing_ends_the_drag_without_dropping() {
    let (mut world, entity) = input_canvas(DRAG_DOC, 200, 200);
    let source = node_index(&world, entity, "#source");
    start_drag(&mut world);

    drag_frame(&mut world, [30.0, 130.0], false);

    let kinds = frame_kinds(&world);
    assert!(
        !kinds.contains(&(UIEventId::DragOver, UIEventPhase::End)),
        "a drag let go over nothing drops on nothing, got {kinds:?}"
    );
    let (node, end) = drag_action(&world, (UIEventId::Drag, UIEventPhase::End));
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
        kinds.contains(&(UIEventId::Drag, UIEventPhase::End)),
        "the drag completes on the element it started on, got {kinds:?}"
    );
    assert!(
        !kinds.contains(&(UIEventId::Click, UIEventPhase::End)),
        "a pointer that carried something did not click what it let go of, got {kinds:?}"
    );
    assert!(
        kinds.contains(&(UIEventId::Press, UIEventPhase::End)),
        "the release itself is still reported, got {kinds:?}"
    );
}

#[test]
fn a_drag_carries_the_value_its_source_holds() {
    let (mut world, _entity) = input_canvas(DRAG_DOC, 200, 200);
    start_drag(&mut world);

    assert_eq!(
        dragged_text(&world, (UIEventId::Drag, UIEventPhase::Start)).as_deref(),
        Some("alpha"),
        "the drag carries the value the author put on the source"
    );

    drag_frame(&mut world, [130.0, 30.0], true);
    drag_frame(&mut world, [130.0, 30.0], false);

    assert_eq!(
        dragged_text(&world, (UIEventId::DragOver, UIEventPhase::End)).as_deref(),
        Some("alpha"),
        "and the drop it lands on receives the same value"
    );
}

#[test]
fn a_source_holding_no_value_carries_none() {
    let (mut world, _entity) = input_canvas(HELD_DRAG_DOC, 200, 200);
    start_drag(&mut world);

    assert_eq!(
        dragged_text(&world, (UIEventId::Drag, UIEventPhase::Start)),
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
        .resource_mut::<UIDocumentStore>()
        .get_mut(entity)
        .unwrap()
        .live_node_mut(holder)
        .unwrap()
        .set_value("disabled", "true");
    drag_frame(&mut world, [130.0, 30.0], true);

    let kinds = frame_kinds(&world);
    let leave_at = kinds
        .iter()
        .position(|kind| *kind == (UIEventId::DragOver, UIEventPhase::Cancel));
    let cancel_at = kinds
        .iter()
        .position(|kind| *kind == (UIEventId::Drag, UIEventPhase::Cancel));
    assert!(
        matches!((leave_at, cancel_at), (Some(leave_at), Some(cancel_at)) if leave_at < cancel_at),
        "the target learns the drag left before the source learns it is off, got {kinds:?}"
    );
    let (node, _) = drag_action(&world, (UIEventId::DragOver, UIEventPhase::Cancel));
    assert_eq!(node, target, "the target it was over hears the exit");
    let (node, cancel) = drag_action(&world, (UIEventId::Drag, UIEventPhase::Cancel));
    assert_eq!(node, source, "the source hears the cancel");
    assert_eq!(
        cancel.target.get(),
        Some(canvas(&world, entity).identify(target)),
        "the cancel still names what it was over when it gave up"
    );

    drag_frame(&mut world, [130.0, 30.0], false);
    assert!(
        !frame_kinds(&world).contains(&(UIEventId::DragOver, UIEventPhase::End)),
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
        !frame_kinds(&world).contains(&(UIEventId::Drag, UIEventPhase::Start)),
        "a second pointer does not open a second drag on the same canvas"
    );
    drag_frame(&mut world, [50.0, 40.0], true);
    let (node, _) = drag_action(&world, (UIEventId::Drag, UIEventPhase::Update));
    assert_eq!(
        node, source,
        "the drag in flight keeps following its source"
    );
}

/// A drag source and two drop targets side by side, the near one inside a
/// control so a test can make it stop accepting input mid-drag.
const TARGETS_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
#source { position: absolute; left: 0; top: 0; width: 60px; height: 60px; }
#holder { position: absolute; left: 100px; top: 0; width: 60px; height: 60px; }
#near { position: absolute; left: 0; top: 0; width: 60px; height: 60px; }
#far { position: absolute; left: 160px; top: 0; width: 60px; height: 60px; }
</style></head><body><div id="source" acacia-drag="card"></div>
<button id="holder"><div id="near" acacia-drop="card"></div></button>
<div id="far" acacia-drop="card"></div></body></html>"#;

/// Where in this frame's actions the first of `kind` is.
fn drag_order(world: &World, kind: (UIEventId, UIEventPhase)) -> usize {
    let kinds = frame_kinds(world);
    kinds
        .iter()
        .position(|seen| *seen == kind)
        .unwrap_or_else(|| panic!("{kind:?} expected in {kinds:?}"))
}

#[test]
fn the_next_target_hears_the_drag_arrive_before_the_last_hears_it_leave() {
    let (mut world, entity) = input_canvas(TARGETS_DOC, 240, 200);
    let (near, far) = (node_index(&world, entity, "#near"), node_index(&world, entity, "#far"));
    start_drag(&mut world);
    drag_frame(&mut world, [130.0, 30.0], true);
    assert_eq!(addressed(&world, (UIEventId::DragOver, UIEventPhase::Start)), [(entity, near)]);

    drag_frame(&mut world, [190.0, 30.0], true);
    assert_eq!(addressed(&world, (UIEventId::DragOver, UIEventPhase::Start)), [(entity, far)]);
    assert_eq!(addressed(&world, (UIEventId::DragOver, UIEventPhase::Cancel)), [(entity, near)]);
    assert!(
        drag_order(&world, (UIEventId::DragOver, UIEventPhase::Start))
            < drag_order(&world, (UIEventId::DragOver, UIEventPhase::Cancel)),
        "dragenter comes before dragleave"
    );
}

#[test]
fn the_target_a_held_drag_is_over_hears_dragover_as_it_arrives_and_moves() {
    let (mut world, entity) = input_canvas(TARGETS_DOC, 240, 200);
    let (source, near) = (node_index(&world, entity, "#source"), node_index(&world, entity, "#near"));
    let dragover = (UIEventId::DragOver, UIEventPhase::Update);
    start_drag(&mut world);
    drag_frame(&mut world, [130.0, 30.0], true);
    assert!(drag_order(&world, (UIEventId::DragOver, UIEventPhase::Start)) < drag_order(&world, dragover));

    drag_frame(&mut world, [135.0, 32.0], true);
    assert_eq!(addressed(&world, (UIEventId::Drag, UIEventPhase::Update)), [(entity, source)]);
    assert_eq!(addressed(&world, dragover), [(entity, near)]);
    assert!(
        drag_order(&world, (UIEventId::Drag, UIEventPhase::Update)) < drag_order(&world, dragover),
        "the source hears the drag move before the target hears it over"
    );
    let (_, over) = drag_action(&world, dragover);
    assert_eq!(over.target.get(), Some(canvas(&world, entity).identify(near)));
    assert_eq!([over.facts.delta_x, over.facts.delta_y], [5.0, 2.0]);

    drag_frame(&mut world, [135.0, 32.0], true);
    assert!(addressed(&world, dragover).is_empty(), "a drag at rest reports nothing");
    assert!(addressed(&world, (UIEventId::Drag, UIEventPhase::Update)).is_empty());

    drag_frame(&mut world, [135.0, 32.0], false);
    assert!(addressed(&world, dragover).is_empty(), "a release drops instead");
    assert_eq!(addressed(&world, (UIEventId::DragOver, UIEventPhase::End)), [(entity, near)]);
}

#[test]
fn a_drag_over_nothing_hears_no_dragover() {
    let (mut world, _) = input_canvas(TARGETS_DOC, 240, 200);
    start_drag(&mut world);
    drag_frame(&mut world, [40.0, 130.0], true);
    assert!(addressed(&world, (UIEventId::DragOver, UIEventPhase::Update)).is_empty());
}

#[test]
fn a_target_that_stops_accepting_input_still_hears_the_drag_leave() {
    let (mut world, entity) = input_canvas(TARGETS_DOC, 240, 200);
    let (holder, near) = (node_index(&world, entity, "#holder"), node_index(&world, entity, "#near"));
    start_drag(&mut world);
    drag_frame(&mut world, [130.0, 30.0], true);

    world
        .resource_mut::<UIDocumentStore>()
        .get_mut(entity)
        .unwrap()
        .live_node_mut(holder)
        .unwrap()
        .set_value("disabled", "true");
    drag_frame(&mut world, [130.0, 30.0], true);

    assert_eq!(addressed(&world, (UIEventId::DragOver, UIEventPhase::Cancel)), [(entity, near)]);
    assert!(addressed(&world, (UIEventId::DragOver, UIEventPhase::Update)).is_empty());
}
