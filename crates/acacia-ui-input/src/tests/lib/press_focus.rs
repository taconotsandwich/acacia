// Where a press puts focus. Web pointer focus moves on press to any enabled
// focusable control or element (`focus` = true, `focus-visible` = false
// except on text fields) and blurs on a primary press landing on an
// unfocusable region, while explicit `focusable="false"` and open popups
// preserve the existing focus.

use super::*;
use acacia_ui_mount::popup::UIPopupBehavior;
use acacia_ui_style::PseudoState;

/// One of each kind of thing a press can land on, down the left of the canvas,
/// a plain box at the top right and bare body under it. `#menu` is written
/// inside `#holder`, parked where no test presses until it opens as a popup,
/// and `#quiet` beside `#part` is written to take no focus.
const PRESS_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#field { position: absolute; left: 0; top: 0; width: 90px; height: 15px; }
#button { position: absolute; left: 0; top: 20px; width: 90px; height: 15px; }
#toggle { position: absolute; left: 0; top: 40px; width: 90px; height: 15px; }
#slider { position: absolute; left: 0; top: 60px; width: 90px; height: 10px; }
#holder { position: absolute; left: 0; top: 75px; width: 90px; height: 20px; }
#part { width: 45px; height: 20px; }
#quiet { position: absolute; left: 50px; top: 0; width: 40px; height: 20px; }
#plain { position: absolute; left: 100px; top: 0; width: 90px; height: 20px; }
#menu { position: absolute; left: 150px; top: 0; width: 40px; height: 20px; }
#row { width: 40px; height: 20px; }
</style></head><body>
  <input id="field"></input>
  <button id="button"></button>
  <input id="toggle" type="checkbox">
  <input id="slider" type="range">
  <div id="holder" tabindex="-1"><div id="part"></div><div id="quiet" acacia-focusable="false"></div><div id="menu"><div id="row"></div></div></div>
  <div id="plain"></div>
</body></html>"#;

const ON_FIELD: [f32; 2] = [20.0, 7.0];
const ON_BUTTON: [f32; 2] = [20.0, 27.0];
const ON_TOGGLE: [f32; 2] = [20.0, 47.0];
const ON_SLIDER: [f32; 2] = [45.0, 65.0];
const ON_PART: [f32; 2] = [20.0, 85.0];
const ON_QUIET: [f32; 2] = [70.0, 85.0];
const ON_PLAIN: [f32; 2] = [120.0, 10.0];
const ON_NOTHING: [f32; 2] = [150.0, 45.0];

/// A canvas of [`PRESS_DOC`] with the text field holding focus.
fn field_focused() -> (World, acacia_core::Entity, Entity) {
    let (mut world, canvas) = navigation_world(PRESS_DOC);
    let field = node_index(&world, canvas, "#field");
    click_at(&mut world, ON_FIELD);
    assert_eq!(focused(&world, canvas), Some(field), "a press focuses a field");
    (world, canvas, field)
}

#[test]
fn a_press_on_a_button_or_a_toggle_focuses_it_with_pointer_modality() {
    let (mut world, entity, field) = field_focused();
    let button = node_index(&world, entity, "#button");
    let toggle = node_index(&world, entity, "#toggle");

    press_at(&mut world, ON_BUTTON);
    assert_eq!(
        focused(&world, entity),
        Some(button),
        "a press focuses a focusable button"
    );
    assert_eq!(
        addressed(&world, (UIEventId::Focus, UIEventPhase::End)),
        vec![(entity, field)],
        "the previous field blurs"
    );
    assert_eq!(
        addressed(&world, (UIEventId::Focus, UIEventPhase::Start)),
        vec![(entity, button)],
        "the button receives Focus::Start"
    );
    {
        let state = canvas(&world, entity);
        let button_pseudo = world
            .get::<acacia_ui_mount::components::UIControlState>(button)
            .unwrap()
            .pseudo_state;
        assert!(button_pseudo.contains(PseudoState::FOCUS));
        assert!(!button_pseudo.contains(PseudoState::FOCUS_VISIBLE));
        assert!(!state.focus_visible);
    }

    release_at(&mut world, ON_BUTTON);
    assert_eq!(
        addressed(&world, (UIEventId::Click, UIEventPhase::End)),
        vec![(entity, button)],
        "the button is still clicked"
    );

    click_at(&mut world, ON_TOGGLE);
    assert_eq!(
        focused(&world, entity),
        Some(toggle),
        "a toggle also focuses from a pointer press"
    );
}

#[test]
fn a_press_on_what_holds_no_focus_blurs_focus() {
    for at in [ON_PLAIN, ON_NOTHING] {
        let (mut world, canvas, field) = field_focused();

        press_at(&mut world, at);
        assert_eq!(
            focused(&world, canvas),
            None,
            "a primary press on non-focusable background clears focus"
        );
        assert_eq!(
            addressed(&world, (UIEventId::Focus, UIEventPhase::End)),
            vec![(canvas, field)]
        );
        assert_eq!(addressed(&world, (UIEventId::Focus, UIEventPhase::Start)), Vec::new());
        release_at(&mut world, at);
    }

    let (mut world, canvas, field) = field_focused();
    report_pointer(&mut world, PRIMARY_WINDOW_ID, ON_PLAIN, &["RightButton"]);
    assert_eq!(
        focused(&world, canvas),
        Some(field),
        "a secondary press on non-focusable background preserves focus"
    );
}

#[test]
fn a_press_on_a_slider_or_an_element_written_focusable_takes_focus() {
    let (mut world, canvas, field) = field_focused();
    let slider = node_index(&world, canvas, "#slider");
    let holder = node_index(&world, canvas, "#holder");

    press_at(&mut world, ON_SLIDER);
    assert_eq!(focused(&world, canvas), Some(slider));
    assert_eq!(
        addressed(&world, (UIEventId::Focus, UIEventPhase::End)),
        vec![(canvas, field)],
        "the field is told it lost focus"
    );
    release_at(&mut world, ON_SLIDER);

    click_at(&mut world, ON_PART);
    assert_eq!(
        focused(&world, canvas),
        Some(holder),
        "a press inside an element written focusable focuses that element"
    );

    click_at(&mut world, ON_FIELD);
    assert_eq!(focused(&world, canvas), Some(field));
}

#[test]
fn a_press_on_an_element_written_to_take_no_focus_focuses_nothing_it_sits_in() {
    let (mut world, canvas, field) = field_focused();
    let quiet = node_index(&world, canvas, "#quiet");

    press_at(&mut world, ON_QUIET);
    assert_eq!(
        addressed(&world, (UIEventId::Press, UIEventPhase::Start)),
        vec![(canvas, quiet)],
        "the press lands on the element"
    );
    assert_eq!(
        focused(&world, canvas),
        Some(field),
        "the element takes the press, so the focusable element it sits in does not take focus"
    );
    assert_eq!(addressed(&world, (UIEventId::Focus, UIEventPhase::End)), Vec::new());
    release_at(&mut world, ON_QUIET);
}

#[test]
fn a_press_on_an_open_menu_focuses_nothing_it_was_written_inside() {
    let (mut world, canvas, field) = field_focused();
    let menu = node_index(&world, canvas, "#menu");
    let anchor = node_index(&world, canvas, "#plain");
    with_canvas_mut(&mut world, canvas, |world, state| {
        state.open_popup(
            world,
            menu,
            UIPopupAnchor::Element(anchor),
            BELOW,
            UIPopupBehavior::menu(),
        );
    });
    settle_documents(&mut world);
    ui_popup_placement_system(&mut world);
    let row = node_index(&world, canvas, "#row");

    // Opened below `#plain`, the menu's row sits at 100,20.
    press_at(&mut world, [120.0, 30.0]);
    assert_eq!(
        addressed(&world, (UIEventId::Press, UIEventPhase::Start)),
        vec![(canvas, row)],
        "the press lands on the menu's row"
    );
    assert_eq!(
        focused(&world, canvas),
        Some(field),
        "a menu is over the document it was written in, so a press on it focuses nothing there"
    );
}

#[test]
fn text_typed_with_the_press_that_focuses_a_field_lands_in_that_field() {
    let (mut world, canvas) = navigation_world(PRESS_DOC);
    let field = node_index(&world, canvas, "#field");

    // A slow frame leaves the press and the keys typed after it to arrive
    // together, before any frame has told the platform the window takes text.
    let frames = world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(PRIMARY_WINDOW_ID, ON_FIELD, &["LeftButton"]);
    window_text(
        &mut world,
        PRIMARY_WINDOW_ID,
        acacia_window::WindowTextEvent::Committed("12".to_owned()),
    );
    route_frame(&mut world);
    assert_eq!(focused(&world, canvas), Some(field));
    assert_eq!(
        canvas_text(&world, canvas, field).as_deref(),
        Some("12"),
        "the press focuses the field before the keys typed after it are read"
    );

    // The keys typed while the focusing frame ran arrive with the release.
    let frames = world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(PRIMARY_WINDOW_ID, ON_FIELD, &[]);
    window_text(
        &mut world,
        PRIMARY_WINDOW_ID,
        acacia_window::WindowTextEvent::Committed("3".to_owned()),
    );
    route_frame(&mut world);
    assert_eq!(canvas_text(&world, canvas, field).as_deref(), Some("123"));
}

/// The text `node` on `canvas` holds.
fn canvas_text(world: &World, canvas: acacia_core::Entity, node: Entity) -> Option<String> {
    world
        .resource::<UIDocumentStore>()
        .get(canvas)
        .and_then(|state| state.direct_text_content(world, node))
}

#[test]
fn a_primary_press_on_empty_space_blurs_another_canvas_while_focusable_false_preserves_it() {
    let front_doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; visibility: hidden; }
#empty { position: absolute; left: 0; top: 0; width: 100px; height: 40px; visibility: visible; }
#quiet { position: absolute; left: 100px; top: 0; width: 100px; height: 40px; visibility: visible; }
</style></head><body><div id="empty"></div><button id="quiet" acacia-focusable="false"></button></body></html>"#;
    let back_doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#field { position: absolute; left: 0; top: 60px; width: 120px; height: 20px; }
</style></head><body><input id="field" value="abc"></input></body></html>"#;
    let (mut world, front) = navigation_world(front_doc);
    let back = mount_routed_canvas(&mut world, back_doc, PRIMARY_WINDOW_ID, -1);
    settle_documents(&mut world);
    let field = node_index(&world, back, "#field");

    click_at(&mut world, [20.0, 70.0]);
    assert_eq!(focused(&world, back), Some(field));

    click_at(&mut world, [150.0, 20.0]);
    assert_eq!(
        focused(&world, back),
        Some(field),
        "focusable=false on another canvas preserves existing focus"
    );

    press_at(&mut world, [20.0, 20.0]);
    assert_eq!(
        focused(&world, back),
        None,
        "primary press on empty div blurs another canvas"
    );
    assert_eq!(
        addressed(&world, (UIEventId::Focus, UIEventPhase::End)),
        vec![(back, field)]
    );
    release_at(&mut world, [20.0, 20.0]);
    let _ = front;
}

#[test]
fn clicking_label_focuses_and_activates_associated_control_without_double_toggling() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#for-lbl { position: absolute; left: 0; top: 0; width: 100px; height: 20px; }
#chk { position: absolute; left: 120px; top: 0; width: 20px; height: 20px; }
#wrap-lbl { position: absolute; left: 0; top: 30px; width: 150px; height: 20px; display: flex; }
#wrap-chk { width: 20px; height: 20px; }
#wrap-txt { width: 100px; height: 20px; }
#name-lbl { position: absolute; left: 0; top: 60px; width: 80px; height: 20px; }
#name-input { position: absolute; left: 90px; top: 60px; width: 100px; height: 20px; }
#dis-lbl { position: absolute; left: 0; top: 90px; width: 100px; height: 20px; }
#dis-chk { position: absolute; left: 120px; top: 90px; width: 20px; height: 20px; }
</style></head><body>
  <label id="for-lbl" for="chk">External Toggle</label>
  <input id="chk" type="checkbox">
  <label id="wrap-lbl"><input id="wrap-chk" type="checkbox"><span id="wrap-txt">Wrap</span></label>
  <label id="name-lbl" for="name-input">Name</label>
  <input id="name-input" type="text">
  <label id="dis-lbl" for="dis-chk">Disabled</label>
  <input id="dis-chk" type="checkbox" disabled>
</body></html>"#;
    let (mut world, entity) = navigation_world(doc);
    let chk = node_index(&world, entity, "#chk");
    let wrap_chk = node_index(&world, entity, "#wrap-chk");
    let name_input = node_index(&world, entity, "#name-input");
    let dis_chk = node_index(&world, entity, "#dis-chk");

    click_at(&mut world, [40.0, 10.0]);
    assert_eq!(focused(&world, entity), Some(chk));
    assert!(canvas(&world, entity).is_checked(&world, chk));

    click_at(&mut world, [50.0, 40.0]);
    assert_eq!(focused(&world, entity), Some(wrap_chk));
    assert!(canvas(&world, entity).is_checked(&world, wrap_chk));

    click_at(&mut world, [10.0, 40.0]);
    assert!(!canvas(&world, entity).is_checked(&world, wrap_chk));

    click_at(&mut world, [20.0, 70.0]);
    assert_eq!(focused(&world, entity), Some(name_input));

    click_at(&mut world, [20.0, 100.0]);
    assert_ne!(focused(&world, entity), Some(dis_chk));
    assert!(!canvas(&world, entity).is_checked(&world, dis_chk));
}

/// HTML §4.10.4: a click on a label is followed by a click at its control,
/// ahead of the change that click makes. A click on the control inside the
/// label is the control's own and is not repeated, and a disabled control
/// hears nothing.
#[test]
fn clicking_a_label_clicks_its_control_before_the_control_changes() {
    const CLICK: (UIEventId, UIEventPhase) = (UIEventId::Click, UIEventPhase::End);
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#for-lbl { position: absolute; left: 0; top: 0; width: 100px; height: 20px; }
#chk { position: absolute; left: 120px; top: 0; width: 20px; height: 20px; }
#wrap-lbl { position: absolute; left: 0; top: 30px; width: 150px; height: 20px; display: flex; }
#wrap-chk { width: 20px; height: 20px; }
#wrap-txt { width: 100px; height: 20px; }
#dis-lbl { position: absolute; left: 0; top: 60px; width: 100px; height: 20px; }
#dis-chk { position: absolute; left: 120px; top: 60px; width: 20px; height: 20px; }
</style></head><body>
  <label id="for-lbl" for="chk">External Toggle</label>
  <input id="chk" type="checkbox">
  <label id="wrap-lbl"><input id="wrap-chk" type="checkbox"><span id="wrap-txt">Wrap</span></label>
  <label id="dis-lbl" for="dis-chk">Disabled</label>
  <input id="dis-chk" type="checkbox" disabled>
</body></html>"#;
    let (mut world, entity) = navigation_world(doc);
    let [for_lbl, chk, wrap_chk, wrap_txt, dis_lbl] =
        ["#for-lbl", "#chk", "#wrap-chk", "#wrap-txt", "#dis-lbl"].map(|id| node_index(&world, entity, id));

    click_at(&mut world, [40.0, 10.0]);
    assert_eq!(addressed(&world, CLICK), [(entity, for_lbl), (entity, chk)]);
    let kinds = frame_kinds(&world);
    let last_click = kinds.iter().rposition(|kind| *kind == CLICK).unwrap();
    let change = kinds.iter().position(|kind| kind.0 == UIEventId::Change).unwrap();
    assert!(last_click < change, "{kinds:?}");

    click_at(&mut world, [50.0, 40.0]);
    assert_eq!(addressed(&world, CLICK), [(entity, wrap_txt), (entity, wrap_chk)]);
    click_at(&mut world, [10.0, 40.0]);
    assert_eq!(addressed(&world, CLICK), [(entity, wrap_chk)]);

    click_at(&mut world, [20.0, 70.0]);
    assert_eq!(addressed(&world, CLICK), [(entity, dis_lbl)]);
}

#[test]
fn label_propagates_hover_active_and_checks_radios_and_indeterminate_checkboxes() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 300px; height: 200px; }
#r1-lbl { position: absolute; left: 0; top: 0; width: 100px; height: 20px; display: flex; }
#r2-lbl { position: absolute; left: 0; top: 30px; width: 100px; height: 20px; display: flex; }
#ind-lbl { position: absolute; left: 0; top: 60px; width: 100px; height: 20px; display: flex; }
input { width: 16px; height: 16px; }
</style></head><body>
  <label id="r1-lbl"><input id="r1" type="radio" name="g" value="one" checked><span>One</span></label>
  <label id="r2-lbl"><input id="r2" type="radio" name="g" value="two"><span>Two</span></label>
  <label id="ind-lbl"><input id="ind" type="checkbox" checked="mixed"><span>Mixed</span></label>
</body></html>"#;
    let (mut world, entity) = navigation_world(doc);
    let r1 = node_index(&world, entity, "#r1");
    let r2 = node_index(&world, entity, "#r2");
    let ind = node_index(&world, entity, "#ind");

    // Hovering and pressing the label propagates :hover and :active to its radio.
    report_pointer(&mut world, PRIMARY_WINDOW_ID, [50.0, 40.0], &[]);
    assert!(
        world
            .get::<acacia_ui_mount::components::UIControlState>(r2)
            .unwrap()
            .pseudo_state
            .contains(acacia_ui_style::PseudoState::HOVER)
    );
    press_at(&mut world, [50.0, 40.0]);
    assert!(
        world
            .get::<acacia_ui_mount::components::UIControlState>(r2)
            .unwrap()
            .pseudo_state
            .contains(acacia_ui_style::PseudoState::ACTIVE)
    );
    release_at(&mut world, [50.0, 40.0]);
    assert!(canvas(&world, entity).is_checked(&world, r2));
    assert!(!canvas(&world, entity).is_checked(&world, r1));
    assert_eq!(focused(&world, entity), Some(r2));

    // Clicking an indeterminate checkbox via its label clears :indeterminate and checks it.
    {
        let views = acacia_ui_mount::UIWorldViews::new(&world);
        let state = canvas(&world, entity);
        assert!(views.tree(&state).is_indeterminate(ind));
    }
    assert!(!canvas(&world, entity).is_checked(&world, ind));
    click_at(&mut world, [50.0, 70.0]);
    {
        let views = acacia_ui_mount::UIWorldViews::new(&world);
        let state = canvas(&world, entity);
        assert!(!views.tree(&state).is_indeterminate(ind));
    }
    assert!(canvas(&world, entity).is_checked(&world, ind));
}

#[test]
fn clicking_children_of_buttons_and_command_invokers_activates_nearest_ancestor() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 400px; height: 300px; }
#outer { position: absolute; left: 0; top: 0; width: 400px; height: 200px; }
#go { position: absolute; left: 0; top: 0; width: 100px; height: 30px; display: flex; }
#go-icon, #go-lbl { width: 40px; height: 30px; }
#open-pop { position: absolute; left: 0; top: 40px; width: 100px; height: 30px; display: flex; }
#pop-lbl { width: 80px; height: 30px; }
#plain { position: absolute; left: 0; top: 80px; width: 100px; height: 30px; display: flex; }
#plain-lbl { width: 80px; height: 30px; }
#custom-for { position: absolute; left: 0; top: 120px; width: 100px; height: 30px; display: flex; }
#custom-lbl { width: 80px; height: 30px; }
#disabled-btn { position: absolute; left: 120px; top: 0; width: 100px; height: 30px; display: flex; }
#disabled-lbl { width: 80px; height: 30px; }
#det { position: absolute; left: 120px; top: 40px; width: 120px; height: 40px; }
#sum { display: flex; width: 120px; height: 30px; }
#in-sum { width: 60px; height: 30px; display: flex; }
#in-sum-lbl { width: 50px; height: 30px; }
#pop { width: 60px; height: 20px; }
</style></head><body>
  <div id="outer" command="--outer">
    <button id="go" command="--go">
      <div id="go-icon"></div><label id="go-lbl">Go</label>
    </button>
    <button id="open-pop" command="show-popover" commandfor="pop">
      <label id="pop-lbl">Open</label>
    </button>
    <button id="plain"><label id="plain-lbl">Plain</label></button>
    <button id="custom-for" command="--refresh" commandfor="panel">
      <label id="custom-lbl">Refresh</label>
    </button>
    <button id="disabled-btn" command="--nope" disabled>
      <label id="disabled-lbl">Off</label>
    </button>
    <details id="det">
      <summary id="sum">
        <button id="in-sum" command="--inner"><label id="in-sum-lbl">Inner</label></button>
      </summary>
    </details>
  </div>
  <div id="panel"></div>
  <div id="pop" popover="manual">Pop</div>
</body></html>"#;
    let (mut world, entity) = navigation_world(doc);
    let go = node_index(&world, entity, "#go");
    let go_icon = node_index(&world, entity, "#go-icon");
    let pop = node_index(&world, entity, "#pop");
    let panel = node_index(&world, entity, "#panel");
    let disabled_btn = node_index(&world, entity, "#disabled-btn");
    let det = node_index(&world, entity, "#det");
    let in_sum = node_index(&world, entity, "#in-sum");

    // 1. Pressing child sets :active on the button; releasing clicks child, bubbles to button, and runs --go.
    press_at(&mut world, [20.0, 15.0]);
    assert!(
        world
            .get::<acacia_ui_mount::components::UIControlState>(go)
            .unwrap()
            .pseudo_state
            .contains(acacia_ui_style::PseudoState::ACTIVE),
        ":active propagates from pressed child to button"
    );
    release_at(&mut world, [20.0, 15.0]);
    assert!(
        !world
            .get::<acacia_ui_mount::components::UIControlState>(go)
            .unwrap()
            .pseudo_state
            .contains(acacia_ui_style::PseudoState::ACTIVE)
    );
    assert_eq!(
        addressed(&world, (UIEventId::Click, UIEventPhase::End)),
        vec![(entity, go_icon)],
        "click targets the child and writes one target record"
    );
    let commands: Vec<_> = world
        .resource::<acacia_events::EngineEventQueue>()
        .current_frame_ui_actions()
        .into_iter()
        .filter(|r| r.event.what() == (UIEventId::Command, UIEventPhase::End))
        .map(|r| match r.event.payload.data().unwrap() {
            acacia_ui_api::UIActionPayloadData::Command(cmd) => (r.node, cmd.action),
            other => panic!("expected command payload, got {other:?}"),
        })
        .collect();
    assert_eq!(commands, vec![(go, acacia_ui_api::UIActionId::from_name("--go"))]);

    // 2. Pressing one child and releasing on a sibling child inside the same button still activates it.
    press_at(&mut world, [20.0, 15.0]);
    release_at(&mut world, [60.0, 15.0]);
    assert_eq!(
        addressed(&world, (UIEventId::Command, UIEventPhase::End)),
        vec![(entity, go)]
    );

    // 3. Clicking child of command="show-popover" commandfor="pop" opens popover without firing --outer;
    // the only command is the built-in's, at #pop.
    click_at(&mut world, [30.0, 55.0]);
    assert!(canvas(&world, entity).popups.is_open(pop));
    assert_eq!(
        addressed(&world, (UIEventId::Command, UIEventPhase::End)),
        vec![(entity, pop)]
    );

    // 4. Clicking child of a plain button stops at the button and does not leak to --outer.
    click_at(&mut world, [30.0, 95.0]);
    assert!(addressed(&world, (UIEventId::Command, UIEventPhase::End)).is_empty());

    // 5. Clicking child of command="--refresh" commandfor="panel" dispatches --refresh on #panel.
    click_at(&mut world, [30.0, 135.0]);
    let target_cmds: Vec<_> = world
        .resource::<acacia_events::EngineEventQueue>()
        .current_frame_ui_actions()
        .into_iter()
        .filter(|r| r.event.what() == (UIEventId::Command, UIEventPhase::End))
        .map(|r| match r.event.payload.data().unwrap() {
            acacia_ui_api::UIActionPayloadData::Command(cmd) => (r.node, cmd.action),
            other => panic!("expected command payload, got {other:?}"),
        })
        .collect();
    assert_eq!(
        target_cmds,
        vec![(panel, acacia_ui_api::UIActionId::from_name("--refresh"))]
    );

    // 6. Clicking child of a disabled button suppresses :active, Click, and Command.
    press_at(&mut world, [150.0, 15.0]);
    assert!(
        !world
            .get::<acacia_ui_mount::components::UIControlState>(disabled_btn)
            .unwrap()
            .pseudo_state
            .contains(acacia_ui_style::PseudoState::ACTIVE)
    );
    release_at(&mut world, [150.0, 15.0]);
    assert!(addressed(&world, (UIEventId::Click, UIEventPhase::End)).is_empty());
    assert!(addressed(&world, (UIEventId::Command, UIEventPhase::End)).is_empty());

    // 7. Clicking child of a button inside <summary> runs the button's command without toggling <details>.
    click_at(&mut world, [140.0, 55.0]);
    assert_eq!(
        addressed(&world, (UIEventId::Command, UIEventPhase::End)),
        vec![(entity, in_sum)]
    );
    assert!(canvas(&world, entity).value_at(&world, det, "open").is_none());
}
