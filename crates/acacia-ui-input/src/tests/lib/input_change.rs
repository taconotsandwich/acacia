//! Web-conformant `input` (live edit) vs `change` (commit) split across
//! form controls (HTML Living Standard §4.10.5.5, §4.10.7, §4.10.11).

use super::*;

fn frame_events(world: &World) -> Vec<(Entity, (UIEventId, UIEventPhase), Option<UIPropertyId>)> {
    world
        .resource::<acacia_events::EngineEventQueue>()
        .current_frame_ui_actions()
        .into_iter()
        .map(|rec| (rec.node, rec.event.what(), rec.event.edited()))
        .collect()
}

#[test]
fn text_input_emits_input_while_typing_and_change_on_enter_or_blur_before_blur() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 200px; height: 200px; display: flex; flex-direction: column; }
#a, #b { width: 160px; height: 28px; }
</style></head><body><input id="a" type="text" value="seed"><input id="b" type="text"></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let [a, b] = ["#a", "#b"].map(|s| node_index(&world, entity, s));

    // Focus #a, then blur without editing -> NO change.
    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    pointer_frame(&mut world, [20.0, 14.0], &["LeftButton"]);
    pointer_frame(&mut world, [20.0, 14.0], &[]);
    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    pointer_frame(&mut world, [20.0, 42.0], &["LeftButton"]);
    pointer_frame(&mut world, [20.0, 42.0], &[]);
    assert!(
        frame_events(&world)
            .iter()
            .all(|&(_, what, _)| what != (UIEventId::Change, UIEventPhase::End)),
        "blurring an untouched text field must not emit change"
    );

    // Focus #a, type -> Input(TEXT) only, no Change.
    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    pointer_frame(&mut world, [20.0, 14.0], &["LeftButton"]);
    pointer_frame(&mut world, [20.0, 14.0], &[]);
    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    type_frame(&mut world, [20.0, 14.0], "!");
    let typed = frame_events(&world);
    assert!(
        typed.contains(&(a, (UIEventId::Input, UIEventPhase::End), Some(UIPropertyId::TEXT))),
        "typing must emit Input(TEXT): {typed:?}"
    );
    assert!(
        typed
            .iter()
            .all(|&(_, what, _)| what != (UIEventId::Change, UIEventPhase::End)),
        "typing must not emit Change(TEXT): {typed:?}"
    );

    // Enter commits Change(TEXT) BEFORE Submit(End).
    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    key_frame(&mut world, [20.0, 14.0], &["Enter"]);
    let submitted: Vec<_> = frame_events(&world)
        .into_iter()
        .filter(|&(node, what, _)| node == a && matches!(what.0, UIEventId::Change | UIEventId::Submit))
        .map(|(_, what, prop)| (what, prop))
        .collect();
    assert_eq!(
        submitted,
        [
            ((UIEventId::Change, UIEventPhase::End), Some(UIPropertyId::TEXT)),
            ((UIEventId::Submit, UIEventPhase::End), None),
        ]
    );

    // Type again, then blur by clicking #b -> Change(TEXT) BEFORE blur and focusout!
    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    type_frame(&mut world, [20.0, 14.0], "2");
    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    pointer_frame(&mut world, [20.0, 42.0], &["LeftButton"]);
    let blurred: Vec<_> = frame_events(&world)
        .into_iter()
        .filter(|&(node, what, _)| {
            (node == a || node == b)
                && matches!(
                    what.0,
                    UIEventId::Change | UIEventId::Focus | UIEventId::FocusIn | UIEventId::FocusOut
                )
        })
        .map(|(node, what, _)| (node, what))
        .collect();
    assert_eq!(
        blurred,
        [
            (a, (UIEventId::Change, UIEventPhase::End)),
            (a, (UIEventId::Focus, UIEventPhase::End)),
            (a, (UIEventId::FocusOut, UIEventPhase::End)),
            (b, (UIEventId::Focus, UIEventPhase::Start)),
            (b, (UIEventId::FocusIn, UIEventPhase::End)),
        ]
    );
}

/// Focus leaving a field that was typed into keeps what was typed and reports
/// it in `change` (HTML §4.10.5.5: the value is committed, never reverted).
#[test]
fn blurring_a_typed_field_keeps_its_value() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 200px; height: 200px; display: flex; flex-direction: column; }
#a, #b { width: 160px; height: 28px; }
</style></head><body><input id="a" type="text" value="seed"><input id="b" type="text"></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let [a, b] = ["#a", "#b"].map(|s| node_index(&world, entity, s));
    pointer_frame(&mut world, [20.0, 14.0], &["LeftButton"]);
    pointer_frame(&mut world, [20.0, 14.0], &[]);
    key_frame(&mut world, [20.0, 14.0], &["End"]);
    key_frame(&mut world, [20.0, 14.0], &[]);
    type_frame(&mut world, [20.0, 14.0], "!");
    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    pointer_frame(&mut world, [20.0, 42.0], &["LeftButton"]);
    pointer_frame(&mut world, [20.0, 42.0], &[]);
    assert_eq!(canvas(&world, entity).focused_node, Some(b));
    assert_eq!(
        canvas(&world, entity).direct_text_content(&world, a).as_deref(),
        Some("seed!")
    );
    assert!(
        frame_events(&world).contains(&(a, (UIEventId::Change, UIEventPhase::End), Some(UIPropertyId::TEXT))),
        "the blur reports the typed value"
    );
}

#[test]
fn range_slider_emits_input_during_drag_and_change_on_release() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 200px; height: 100px; }
#s { width: 160px; height: 24px; }
</style></head><body><input id="s" type="range" min="0" max="100" value="0"></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 100);
    let slider = node_index(&world, entity, "#s");

    // Press and drag -> Input(VALUE), no Change(VALUE).
    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    pointer_frame(&mut world, [80.0, 12.0], &["LeftButton"]);
    let during_press = frame_events(&world);
    assert!(
        during_press.contains(&(slider, (UIEventId::Input, UIEventPhase::End), Some(UIPropertyId::VALUE))),
        "slider press must emit Input(VALUE): {during_press:?}"
    );
    assert!(
        during_press
            .iter()
            .all(|&(_, what, _)| what != (UIEventId::Change, UIEventPhase::End)),
        "slider press must not emit Change(VALUE) before release: {during_press:?}"
    );

    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    pointer_frame(&mut world, [120.0, 12.0], &["LeftButton"]);
    let during_drag = frame_events(&world);
    assert!(during_drag.contains(&(slider, (UIEventId::Input, UIEventPhase::End), Some(UIPropertyId::VALUE))));
    assert!(
        during_drag
            .iter()
            .all(|&(_, what, _)| what != (UIEventId::Change, UIEventPhase::End))
    );

    // Release -> Change(VALUE) once.
    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    pointer_frame(&mut world, [120.0, 12.0], &[]);
    let on_release = frame_events(&world);
    assert!(
        on_release.contains(&(
            slider,
            (UIEventId::Change, UIEventPhase::End),
            Some(UIPropertyId::VALUE)
        )),
        "slider release must commit Change(VALUE): {on_release:?}"
    );
}

#[test]
fn a_slider_disabled_mid_drag_commits_on_no_release() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 200px; height: 100px; display: flex; flex-direction: column; }
#s, #b { width: 160px; height: 24px; }
</style></head><body><input id="s" type="range" min="0" max="100" value="0"><button id="b">Go</button></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 100);
    pointer_frame(&mut world, [80.0, 12.0], &["LeftButton"]);
    pointer_frame(&mut world, [120.0, 12.0], &["LeftButton"]);
    let handle = canvas(&world, entity).element_handle(&world, "s").unwrap();
    with_canvas_mut(&mut world, entity, |world, state| {
        assert_eq!(
            acacia_ui_mount::set_presentation_enabled(world, state, handle, false),
            Ok(true)
        );
    });

    // The release lets go of a slider that can no longer report, and the
    // click on the button after it is the button's alone.
    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    pointer_frame(&mut world, [120.0, 12.0], &[]);
    pointer_frame(&mut world, [20.0, 36.0], &["LeftButton"]);
    pointer_frame(&mut world, [20.0, 36.0], &[]);
    let events = frame_events(&world);
    assert!(
        events
            .iter()
            .all(|&(_, what, _)| what != (UIEventId::Change, UIEventPhase::End)),
        "a drag its slider was disabled during commits nothing: {events:?}"
    );
    let button = node_index(&world, entity, "#b");
    assert!(
        events
            .iter()
            .any(|&(node, what, _)| node == button && what == (UIEventId::Click, UIEventPhase::End)),
        "the button still takes its click: {events:?}"
    );
}

#[test]
fn a_checkbox_emits_input_then_change() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 200px; height: 100px; }
#chk { width: 24px; height: 24px; }
</style></head><body><input id="chk" type="checkbox"></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 100);
    let chk = node_index(&world, entity, "#chk");

    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    pointer_frame(&mut world, [12.0, 12.0], &["LeftButton"]);
    pointer_frame(&mut world, [12.0, 12.0], &[]);
    let edits: Vec<_> = frame_events(&world)
        .into_iter()
        .filter(|&(node, what, _)| node == chk && matches!(what.0, UIEventId::Input | UIEventId::Change))
        .map(|(_, what, prop)| (what, prop))
        .collect();
    assert_eq!(
        edits,
        [
            ((UIEventId::Input, UIEventPhase::End), Some(UIPropertyId::VALUE)),
            ((UIEventId::Change, UIEventPhase::End), Some(UIPropertyId::VALUE)),
        ]
    );
}

#[test]
fn a_select_emits_input_then_change_for_each_property_it_changed() {
    let (mut world, canvas) = navigation_world(concat!(
        r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
select { width: 100px; height: 20px; }
</style></head><body><select id="pick">"#,
        r#"<option value="a">A</option><option value="b">B</option></select></body></html>"#,
    ));
    let select = node_index(&world, canvas, "#pick");
    tab_key(&mut world);

    let cursor = world.resource::<acacia_events::EngineEventQueue>().next_cursor();
    tap_key(&mut world, &[], "End");
    let edits: Vec<_> = world
        .resource::<acacia_events::EngineEventQueue>()
        .ui_actions()
        .iter()
        .filter(|record| record.event.sequence >= cursor && record.node == select)
        .filter(|record| matches!(record.event.event, UIEventId::Input | UIEventId::Change))
        .map(|record| (record.event.what(), record.event.edited()))
        .collect();
    assert_eq!(
        edits,
        [
            (
                (UIEventId::Input, UIEventPhase::End),
                Some(UIPropertyId::SELECTED_INDEX)
            ),
            ((UIEventId::Input, UIEventPhase::End), Some(UIPropertyId::SELECTED_KEYS)),
            (
                (UIEventId::Change, UIEventPhase::End),
                Some(UIPropertyId::SELECTED_INDEX)
            ),
            (
                (UIEventId::Change, UIEventPhase::End),
                Some(UIPropertyId::SELECTED_KEYS)
            ),
        ]
    );
}

#[test]
fn a_number_spin_step_emits_input_then_change() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 200px; height: 100px; }
#n { width: 160px; height: 28px; }
</style></head><body><input id="n" type="number" value="2"></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 100);
    let n = node_index(&world, entity, "#n");
    pointer_frame(&mut world, [20.0, 14.0], &["LeftButton"]);
    pointer_frame(&mut world, [20.0, 14.0], &[]);

    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    key_frame(&mut world, [20.0, 14.0], &["ArrowUp"]);
    let edits: Vec<_> = frame_events(&world)
        .into_iter()
        .filter(|&(node, what, _)| node == n && matches!(what.0, UIEventId::Input | UIEventId::Change))
        .map(|(_, what, prop)| (what, prop))
        .collect();
    assert_eq!(
        edits,
        [
            ((UIEventId::Input, UIEventPhase::End), Some(UIPropertyId::TEXT)),
            ((UIEventId::Input, UIEventPhase::End), Some(UIPropertyId::VALUE)),
            ((UIEventId::Change, UIEventPhase::End), Some(UIPropertyId::TEXT)),
            ((UIEventId::Change, UIEventPhase::End), Some(UIPropertyId::VALUE)),
        ]
    );
}

#[test]
fn escape_clearing_a_search_field_emits_input_then_change() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 200px; height: 100px; }
#s { width: 160px; height: 28px; }
</style></head><body><input id="s" type="search" value="needle"></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 100);
    let s = node_index(&world, entity, "#s");
    pointer_frame(&mut world, [20.0, 14.0], &["LeftButton"]);
    pointer_frame(&mut world, [20.0, 14.0], &[]);

    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    key_frame(&mut world, [20.0, 14.0], &["Escape"]);
    let edits: Vec<_> = frame_events(&world)
        .into_iter()
        .filter(|&(node, what, _)| node == s && matches!(what.0, UIEventId::Input | UIEventId::Change))
        .map(|(_, what, prop)| (what, prop))
        .collect();
    assert_eq!(
        edits,
        [
            ((UIEventId::Input, UIEventPhase::End), Some(UIPropertyId::TEXT)),
            ((UIEventId::Change, UIEventPhase::End), Some(UIPropertyId::TEXT)),
        ]
    );
}

#[test]
fn a_programmatic_write_to_the_focused_field_is_no_change_on_blur() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 200px; height: 200px; display: flex; flex-direction: column; }
#a, #b { width: 160px; height: 28px; }
</style></head><body><input id="a" type="text" value="seed"><input id="b" type="text"></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    pointer_frame(&mut world, [20.0, 14.0], &["LeftButton"]);
    pointer_frame(&mut world, [20.0, 14.0], &[]);
    let handle = canvas(&world, entity).element_handle(&world, "a").unwrap();
    with_canvas_mut(&mut world, entity, |world, state| {
        assert_eq!(
            acacia_ui_mount::set_presentation_text(world, state, handle, "script"),
            Ok(true)
        );
    });

    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    pointer_frame(&mut world, [20.0, 42.0], &["LeftButton"]);
    assert!(
        frame_events(&world)
            .iter()
            .all(|&(_, what, _)| what != (UIEventId::Change, UIEventPhase::End)),
        "a value the script wrote is the committed value, so leaving the field changes nothing"
    );
}

#[test]
fn a_split_view_drag_emits_input_and_its_release_emits_change() {
    let (mut world, entity) = navigation_world(concat!(
        r#"<!DOCTYPE html><html><head><style>
html, body { width: 100%; height: 100%; margin: 0; padding: 0; }
acacia-split-view { width: 200px; height: 80px; }
#first { min-width: 60px; max-width: 120px; }
#second { min-width: 80px; }
</style></head><body><acacia-split-view id="split" value="0.5">"#,
        r#"<div id="first"></div><div id="second"></div></acacia-split-view></body></html>"#,
    ));
    let split = node_index(&world, entity, "#split");
    let x = 97.0 + controls::split::THICKNESS / 2.0;
    let input = (UIEventId::Input, UIEventPhase::End);

    report_pointer(&mut world, PRIMARY_WINDOW_ID, [x, 40.0], &["LeftButton"]);
    report_pointer(&mut world, PRIMARY_WINDOW_ID, [x + 10.0, 40.0], &["LeftButton"]);
    assert_eq!(addressed(&world, input), [(entity, split)]);
    assert!(addressed_change(&world, UIPropertyId::VALUE).is_empty());

    report_pointer(&mut world, PRIMARY_WINDOW_ID, [x + 10.0, 40.0], &[]);
    assert!(addressed(&world, input).is_empty());
    assert_eq!(addressed_change(&world, UIPropertyId::VALUE), [(entity, split)]);
}
