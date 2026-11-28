// Where a press puts focus. Slint moves focus on a press only to what takes it
// on a click -- a text field, a slider, a select, an element written to hold
// focus -- and never clears it: its buttons, check boxes, radios and tabs keep
// their focus scope out of the press, and a press nothing takes focus from
// leaves focus where it was.

use super::*;
use acacia_ui_mount::popup::UiPopupBehavior;

/// One of each kind of thing a press can land on, down the left of the canvas,
/// a plain box at the top right and bare body under it. `#menu` is written
/// inside `#holder`, parked where no test presses until it opens as a popup,
/// and `#quiet` beside `#part` is written to take no focus.
const PRESS_DOC: &str = r#"<html><head><style>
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
  <toggle id="toggle"></toggle>
  <slider id="slider"></slider>
  <div id="holder" tab-index="-1"><div id="part"></div><div id="quiet" focusable="false"></div><div id="menu"><div id="row"></div></div></div>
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
fn field_focused() -> (World, acacia_core::Entity, u32) {
    let (mut world, canvas) = navigation_world(PRESS_DOC);
    let field = node_index(&world, canvas, "#field");
    click_at(&mut world, ON_FIELD);
    assert_eq!(
        focused(&world, canvas),
        Some(field),
        "a press focuses a field"
    );
    (world, canvas, field)
}

#[test]
fn a_press_on_a_button_or_a_toggle_leaves_focus_where_it_was() {
    let (mut world, canvas, field) = field_focused();
    let button = node_index(&world, canvas, "#button");

    press_at(&mut world, ON_BUTTON);
    assert_eq!(
        focused(&world, canvas),
        Some(field),
        "a button takes no focus from a press, so the field keeps it"
    );
    assert_eq!(
        addressed(&world, (UiEventId::Focus, UiEventPhase::End)),
        Vec::new(),
        "nothing lost focus"
    );
    release_at(&mut world, ON_BUTTON);
    assert_eq!(
        addressed(&world, (UiEventId::Click, UiEventPhase::End)),
        vec![(canvas, button)],
        "the button is still clicked"
    );

    click_at(&mut world, ON_TOGGLE);
    assert_eq!(
        focused(&world, canvas),
        Some(field),
        "a toggle takes no focus from a press either"
    );
}

#[test]
fn a_press_on_what_holds_no_focus_leaves_focus_where_it_was() {
    let (mut world, canvas, field) = field_focused();

    for at in [ON_PLAIN, ON_NOTHING] {
        press_at(&mut world, at);
        assert_eq!(
            focused(&world, canvas),
            Some(field),
            "a press nothing takes focus from does not clear it"
        );
        assert_eq!(
            addressed(&world, (UiEventId::Focus, UiEventPhase::End)),
            Vec::new()
        );
        release_at(&mut world, at);
    }
}

#[test]
fn a_press_on_a_slider_or_an_element_written_focusable_takes_focus() {
    let (mut world, canvas, field) = field_focused();
    let slider = node_index(&world, canvas, "#slider");
    let holder = node_index(&world, canvas, "#holder");

    press_at(&mut world, ON_SLIDER);
    assert_eq!(focused(&world, canvas), Some(slider));
    assert_eq!(
        addressed(&world, (UiEventId::Focus, UiEventPhase::End)),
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
        addressed(&world, (UiEventId::Press, UiEventPhase::Start)),
        vec![(canvas, quiet)],
        "the press lands on the element"
    );
    assert_eq!(
        focused(&world, canvas),
        Some(field),
        "the element takes the press, so the focusable element it sits in does not take focus"
    );
    assert_eq!(
        addressed(&world, (UiEventId::Focus, UiEventPhase::End)),
        Vec::new()
    );
    release_at(&mut world, ON_QUIET);
}

#[test]
fn a_press_on_an_open_menu_focuses_nothing_it_was_written_inside() {
    let (mut world, canvas, field) = field_focused();
    let menu = node_index(&world, canvas, "#menu");
    let anchor = node_index(&world, canvas, "#plain");
    world
        .resource_mut::<UiDocumentStore>()
        .get_mut(canvas)
        .expect("the canvas is mounted")
        .open_popup(
            menu,
            UiPopupAnchor::Element(anchor),
            BELOW,
            UiPopupBehavior::menu(),
        );
    settle_documents(&mut world);
    ui_popup_placement_system(&mut world);
    let row = node_index(&world, canvas, "#row");

    // Opened below `#plain`, the menu's row sits at 100,20.
    press_at(&mut world, [120.0, 30.0]);
    assert_eq!(
        addressed(&world, (UiEventId::Press, UiEventPhase::Start)),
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
fn canvas_text(world: &World, canvas: acacia_core::Entity, node: u32) -> Option<String> {
    world
        .resource::<UiDocumentStore>()
        .get(canvas)
        .and_then(|state| state.direct_text_content(node))
}
