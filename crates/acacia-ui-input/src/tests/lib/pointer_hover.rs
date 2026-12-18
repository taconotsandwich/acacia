// What the pointer makes hover, and for how long. `:hover` and `:active` hold
// on the element under the pointer and on everything it sits inside, as HTML
// defines them; a window hovers whether or not the keyboard is in it; the
// pointer leaving a window ends that window's hover and no other; and content
// that scrolls under a still pointer takes the hover with it.

use super::*;
use acacia_ui_style::PseudoState;

/// A row holding a label, a second element under it, and fills that say
/// which state the row is in.
const ROW_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#row { width: 180px; height: 40px; padding: 10px; }
#label { width: 60px; height: 20px; }
#other { width: 200px; height: 40px; }
#row:hover { background-color: #ff0000; }
#row:active { background-color: #0000ff; }
</style></head><body><div id="row"><div id="label"></div></div><div id="other"></div></body></html>"#;

/// On the label, which sits inside the row.
const ON_LABEL: [f32; 2] = [20.0, 20.0];
/// On the element under the row, and on no part of the row.
const ON_OTHER: [f32; 2] = [20.0, 75.0];

const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
const BLUE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

/// The fill `node` resolved to, as `[r, g, b, a]`.
fn fill(world: &World, entity: acacia_core::Entity, node: u32) -> [f32; 4] {
    let color = canvas(world, entity).style(node).background_color;
    [color.r, color.g, color.b, color.a]
}

/// Whether two fills are the same colour.
fn same(left: [f32; 4], right: [f32; 4]) -> bool {
    left.iter().zip(right).all(|(a, b)| (a - b).abs() < 0.01)
}

/// Whether `node` holds `state`.
fn holds(world: &World, entity: acacia_core::Entity, node: u32, state: PseudoState) -> bool {
    canvas(world, entity)
        .view()
        .live_node(node)
        .unwrap()
        .state()
        .pseudo_state
        .contains(state)
}

/// The pointer leaves `window`, and the frame that reports it is routed on
/// its own. `ends_press` is the web's leave, which lets go of a held press.
fn leave_window(world: &mut World, window: acacia_window::WindowId, ends_press: bool) {
    let frames = world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.ingest(&acacia_window::WindowEvent {
        id: window,
        kind: acacia_window::WindowEventKind::PointerLeft {
            pointer: acacia_window::PointerId::MOUSE,
            ends_press,
        },
    });
    route_frame(world);
    ui_style_resolution_system(world);
}

#[test]
fn hover_and_active_hold_on_the_element_under_the_pointer_and_everything_around_it() {
    let (mut world, entity) = input_canvas(ROW_DOC, 200, 100);
    let [body, row, label, other] =
        ["body", "#row", "#label", "#other"].map(|selector| node_index(&world, entity, selector));

    pointer_frame(&mut world, ON_LABEL, &[]);
    assert_eq!(canvas(&world, entity).hovered_node, Some(label));
    for node in [label, row, body] {
        assert!(
            holds(&world, entity, node, PseudoState::HOVER),
            "node {node} holds the pointer, so it is hovered"
        );
    }
    assert!(!holds(&world, entity, other, PseudoState::HOVER));
    assert!(
        same(fill(&world, entity, row), RED),
        "a row paints its hover fill while the pointer is on its label"
    );

    pointer_frame(&mut world, ON_LABEL, &["LeftButton"]);
    for node in [label, row, body] {
        assert!(
            holds(&world, entity, node, PseudoState::ACTIVE),
            "node {node} holds the press, so it is active"
        );
    }
    assert!(!holds(&world, entity, other, PseudoState::ACTIVE));
    assert!(
        same(fill(&world, entity, row), BLUE),
        "a press on the label is a press on the row"
    );

    pointer_frame(&mut world, ON_LABEL, &[]);
    for node in [label, row, body] {
        assert!(!holds(&world, entity, node, PseudoState::ACTIVE));
    }
    assert!(same(fill(&world, entity, row), RED));

    pointer_frame(&mut world, ON_OTHER, &[]);
    assert_eq!(canvas(&world, entity).hovered_node, Some(other));
    for node in [label, row] {
        assert!(!holds(&world, entity, node, PseudoState::HOVER));
    }
    assert!(holds(&world, entity, body, PseudoState::HOVER));
    assert_eq!(
        fill(&world, entity, row)[3],
        0.0,
        "moving off the row takes its hover fill away"
    );
}

#[test]
fn a_pointer_leaving_a_window_ends_that_windows_hover_and_no_other() {
    let (mut world, on_primary, on_second) = two_window_input_world(ROW_DOC, ROW_DOC);
    let [html, body, row, label] =
        ["html", "body", "#row", "#label"].map(|selector| node_index(&world, on_primary, selector));
    let second_label = node_index(&world, on_second, "#label");

    pointer_on(&mut world, SECOND_WINDOW, ON_LABEL, &[]);
    pointer_on(&mut world, PRIMARY_WINDOW_ID, ON_LABEL, &[]);
    assert_eq!(canvas(&world, on_primary).hovered_node, Some(label));
    assert_eq!(canvas(&world, on_second).hovered_node, Some(second_label));

    leave_window(&mut world, PRIMARY_WINDOW_ID, false);
    assert_eq!(
        canvas(&world, on_primary).hovered_node,
        None,
        "the window the pointer left hovers nothing"
    );
    assert!(!holds(&world, on_primary, row, PseudoState::HOVER));
    assert_eq!(
        addressed(&world, (UIEventId::Hover, UIEventPhase::End)),
        vec![
            (on_primary, label),
            (on_primary, row),
            (on_primary, body),
            (on_primary, html),
        ],
        "and tells every left ancestor innermost-first that the pointer has gone"
    );
    assert_eq!(
        canvas(&world, on_second).hovered_node,
        Some(second_label),
        "the other window keeps its own hover"
    );

    world.resource_mut::<acacia_window::WindowInputFrames>().begin_frame();
    route_frame(&mut world);
    assert_eq!(
        canvas(&world, on_primary).hovered_node,
        None,
        "a pointer that has left is over nothing on the frames after it too"
    );

    pointer_on(&mut world, PRIMARY_WINDOW_ID, ON_LABEL, &[]);
    assert_eq!(
        canvas(&world, on_primary).hovered_node,
        Some(label),
        "coming back hovers again"
    );
}

#[test]
fn a_held_press_keeps_a_native_window_and_the_web_lets_go_of_it() {
    for ends_press in [false, true] {
        let (mut world, on_primary, _) = two_window_input_world(ROW_DOC, ROW_DOC);
        let [row, label] = ["#row", "#label"].map(|selector| node_index(&world, on_primary, selector));
        pointer_on(&mut world, PRIMARY_WINDOW_ID, ON_LABEL, &["LeftButton"]);
        assert!(holds(&world, on_primary, row, PseudoState::ACTIVE));

        leave_window(&mut world, PRIMARY_WINDOW_ID, ends_press);
        if ends_press {
            // A canvas hears no release outside itself, so the web lets go at
            // once, and nothing the press was on is clicked.
            assert_eq!(canvas(&world, on_primary).hovered_node, None);
            assert!(!holds(&world, on_primary, row, PseudoState::ACTIVE));
            assert!(!holds(&world, on_primary, row, PseudoState::HOVER));
            assert!(!frame_kinds(&world).contains(&(UIEventId::Click, UIEventPhase::End)));
        } else {
            // A native window keeps a held pointer until it lets go.
            assert_eq!(canvas(&world, on_primary).hovered_node, Some(label));
            assert!(holds(&world, on_primary, row, PseudoState::ACTIVE));
        }
    }
}

#[test]
fn a_window_the_keyboard_is_not_in_still_hovers() {
    let (mut world, on_primary, on_second) = two_window_input_world(ROW_DOC, ROW_DOC);
    let [row, label] = ["#row", "#label"].map(|selector| node_index(&world, on_primary, selector));

    focus_window(&mut world, SECOND_WINDOW);
    pointer_on(&mut world, PRIMARY_WINDOW_ID, ON_LABEL, &[]);
    ui_style_resolution_system(&mut world);
    assert_eq!(
        canvas(&world, on_primary).hovered_node,
        Some(label),
        "a pointer over a window hovers it, whichever window has the keys"
    );
    assert!(same(fill(&world, on_primary, row), RED));
    assert_eq!(
        canvas(&world, on_second).hovered_node,
        None,
        "the window with the keys has had no pointer, so none rests at its origin"
    );
}

/// Four 40-pixel rows in a 100-pixel box that scrolls.
const LIST_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#list { width: 200px; height: 100px; overflow-y: scroll; }
.row { height: 40px; }
.row:hover { background-color: #ff0000; }
</style></head><body><div id="list">
<div id="a" class="row"></div><div id="b" class="row"></div>
<div id="c" class="row"></div><div id="d" class="row"></div>
</div></body></html>"#;

#[test]
fn hover_follows_content_that_scrolls_under_a_still_pointer() {
    let (mut world, entity) = input_canvas(LIST_DOC, 200, 200);
    let demand = acacia_app::FrameDemand::new(
        acacia_app::FrameUpdateMode::OnDemand,
        acacia_app::FrameRenderMode::OnDemand,
    );
    world.insert_resource(demand.clone());
    let [a, b] = ["#a", "#b"].map(|selector| node_index(&world, entity, selector));

    pointer_frame(&mut world, [20.0, 20.0], &[]);
    assert_eq!(canvas(&world, entity).hovered_node, Some(a));
    let _ = demand.take_work();

    // One row's height of travel brings the second row under the pointer. The
    // frame that scrolled reads what the pointer is over once the box moved,
    // so hover follows the content in that frame rather than a frame behind,
    // where Slint's synthesized move lags it.
    drive_window_wheel(&mut world, [20.0, 20.0], &[], [0.0, -40.0]);
    interaction_frame(&mut world);
    assert_eq!(
        canvas(&world, entity).hovered_node,
        Some(b),
        "the row now under the still pointer is hovered in the frame that scrolled"
    );
    assert!(same(fill(&world, entity, b), RED));
    assert_eq!(fill(&world, entity, a)[3], 0.0);
    assert!(
        !demand.has_update_work(),
        "hover has caught up already, so no frame is asked for after it"
    );
}

#[test]
fn content_a_key_scrolls_under_a_still_pointer_asks_for_the_frame_that_hovers_it() {
    let doc = LIST_DOC.replace(r#"<div id="list">"#, r#"<div id="list" tabindex="0">"#);
    let (mut world, entity) = input_canvas(&doc, 200, 200);
    let demand = acacia_app::FrameDemand::new(
        acacia_app::FrameUpdateMode::OnDemand,
        acacia_app::FrameRenderMode::OnDemand,
    );
    world.insert_resource(demand.clone());
    let [a, c, list] = ["#a", "#c", "#list"].map(|selector| node_index(&world, entity, selector));

    pointer_frame(&mut world, [20.0, 20.0], &[]);
    assert_eq!(canvas(&world, entity).hovered_node, Some(a));
    {
        let store = world.resource_mut::<UIDocumentStore>();
        let state = store.get_mut(entity).unwrap();
        let element = state.identify(list);
        acacia_ui_mount::try_presentation_focus(state, None, entity, element).unwrap();
    }
    let _ = demand.take_work();

    // The keys are routed after the frame read what the pointer is over, so
    // content they move leaves that reading stale.
    key_frame(&mut world, [20.0, 20.0], &["PageDown"]);
    assert_eq!(offset_of(&world, entity, "#list"), [0.0, 60.0]);
    assert_eq!(canvas(&world, entity).hovered_node, Some(a));
    assert!(
        demand.has_update_work(),
        "content moved under the pointer asks for the frame that reads it again"
    );

    key_frame(&mut world, [20.0, 20.0], &[]);
    assert_eq!(
        canvas(&world, entity).hovered_node,
        Some(c),
        "the row the keys brought under the still pointer is hovered next frame"
    );
}

/// A box that scrolls across and not down, over content three times as wide.
const ACROSS_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
#across { position: absolute; left: 0; top: 0; width: 100px; height: 50px;
          overflow-x: scroll; overflow-y: hidden; }
#wide { position: absolute; left: 0; top: 0; width: 300px; height: 50px; }
</style></head><body><div id="across"><div id="wide"></div></div></body></html>"#;

#[test]
fn shift_turns_a_vertical_wheel_horizontal_except_on_macos() {
    let (mut world, entity) = input_canvas(ACROSS_DOC, 200, 200);
    let across = node_index(&world, entity, "#across");

    drive_window_wheel(&mut world, [20.0, 20.0], &[], [0.0, -60.0]);
    route_frame(&mut world);
    assert_eq!(
        canvas(&world, entity)
            .view()
            .live_node(across)
            .unwrap()
            .state()
            .scroll_offset,
        [0.0, 0.0],
        "a vertical wheel has nothing to move in a box that only scrolls across"
    );

    drive_window_wheel(&mut world, [20.0, 20.0], &[], [0.0, -60.0]);
    window_keys(&mut world, PRIMARY_WINDOW_ID, &["ShiftLeft"]);
    route_frame(&mut world);
    let offset = canvas(&world, entity)
        .view()
        .live_node(across)
        .unwrap()
        .state()
        .scroll_offset;
    if cfg!(target_os = "macos") {
        // macOS turns a shifted wheel itself, so what it reports is already
        // the axis the user meant.
        assert_eq!(offset, [0.0, 0.0]);
    } else {
        assert_eq!(
            offset,
            [60.0, 0.0],
            "a shifted wheel scrolls across, as Slint's does off macOS"
        );
    }
}

/// A panel inside a frame, holding a row and an element after the row, beside
/// an element outside both. The row fills while it is hovered, and the panel
/// fills the element after the row while the panel is.
const READERS_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#row { width: 180px; height: 30px; }
#label { width: 60px; height: 20px; }
#after, #outside { width: 200px; height: 30px; }
#row:hover { background-color: #ff0000; }
#panel:hover #after { background-color: #0000ff; }
</style></head><body><div id="frame"><div id="panel"><div id="row"><div id="label"></div></div><div id="after"></div></div></div><div id="outside"></div></body></html>"#;

/// Whether `node` waits to be restyled.
fn restyled(world: &World, entity: acacia_core::Entity, node: u32) -> bool {
    canvas(world, entity)
        .view()
        .live_node(node)
        .unwrap()
        .state()
        .dirty
        .contains(DirtyFlags::STYLE_DIRTY)
}

#[test]
fn a_hover_change_restyles_only_what_a_rule_reads_it_for() {
    let (mut world, entity) = input_canvas(READERS_DOC, 200, 100);
    let [frame, panel, row, label, after, outside] = ["#frame", "#panel", "#row", "#label", "#after", "#outside"]
        .map(|selector| node_index(&world, entity, selector));
    pointer_frame(&mut world, [20.0, 75.0], &[]);
    assert_eq!(canvas(&world, entity).hovered_node, Some(outside));

    // The move onto the label is routed and looked at before styles resolve.
    drive_window_pointer(&mut world, [20.0, 10.0], &[]);
    step_ui_input(&mut world);
    for node in [frame, panel, row, label] {
        assert!(holds(&world, entity, node, PseudoState::HOVER));
    }
    assert!(
        !restyled(&world, entity, frame),
        "no rule reads the frame hovered, so it is not restyled with everything in it"
    );
    assert!(
        !restyled(&world, entity, outside),
        "no rule reads the element the pointer left"
    );
    assert!(restyled(&world, entity, row), "the row's rule reads it");
    assert!(restyled(&world, entity, label), "the label inherits from the row");
    assert!(
        restyled(&world, entity, after),
        "the panel's rule reaches the element after the row"
    );

    ui_style_resolution_system(&mut world);
    assert!(same(fill(&world, entity, row), RED));
    assert!(same(fill(&world, entity, after), BLUE));
    pointer_frame(&mut world, [20.0, 75.0], &[]);
    assert_eq!(fill(&world, entity, row)[3], 0.0);
    assert_eq!(fill(&world, entity, after)[3], 0.0);
}

#[test]
fn pointerenter_and_pointerleave_traverse_ancestor_chains_with_lca_trimming() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 200px; height: 200px; }
#card { width: 100px; height: 100px; display: flex; flex-direction: column; }
#a, #b { width: 100px; height: 50px; }
#outside { width: 100px; height: 100px; }
</style></head><body><div id="card"><div id="a"></div><div id="b"></div></div><div id="outside"></div></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let [html, body, card, a, b, outside] =
        ["html", "body", "#card", "#a", "#b", "#outside"].map(|s| node_index(&world, entity, s));

    let frame_nodes = |world: &World, kind: (UIEventId, UIEventPhase)| -> Vec<u32> {
        world
            .resource::<acacia_events::EngineEventQueue>()
            .current_frame_ui_actions()
            .into_iter()
            .filter(|rec| rec.event.what() == kind)
            .map(|rec| rec.node)
            .collect()
    };

    // Initial entry onto #a fires pointerenter outermost-first: html -> body -> card -> a.
    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    pointer_frame(&mut world, [20.0, 20.0], &[]);
    assert_eq!(
        frame_nodes(&world, (UIEventId::Hover, UIEventPhase::Start)),
        vec![html, body, card, a]
    );
    assert!(frame_nodes(&world, (UIEventId::Hover, UIEventPhase::End)).is_empty());

    // Moving from sibling #a to #b inside #card fires only leave(#a) then enter(#b).
    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    pointer_frame(&mut world, [20.0, 70.0], &[]);
    assert_eq!(frame_nodes(&world, (UIEventId::Hover, UIEventPhase::End)), vec![a]);
    assert_eq!(frame_nodes(&world, (UIEventId::Hover, UIEventPhase::Start)), vec![b]);

    // Leaving #card onto #outside fires leave(#b) -> leave(#card), then enter(#outside).
    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    pointer_frame(&mut world, [20.0, 130.0], &[]);
    assert_eq!(
        frame_nodes(&world, (UIEventId::Hover, UIEventPhase::End)),
        vec![b, card]
    );
    assert_eq!(
        frame_nodes(&world, (UIEventId::Hover, UIEventPhase::Start)),
        vec![outside]
    );
}
