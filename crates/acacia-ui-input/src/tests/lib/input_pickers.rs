// A color input opens its picker when activated and closes it when activated
// again. While it is open, a pointer dragging across the colour area and the
// arrow keys pick a colour, each pick an `input` at the input; a close that
// keeps the pick is one `change`, and Escape puts back the colour it opened
// with.

use super::*;
use acacia_ui_api::{UIEventId, UIEventPhase};
use acacia_ui_mount::systems::controls::picker;

const PAGE: &str = r##"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#pick { position: absolute; left: 20px; top: 20px; }
#away { position: absolute; left: 340px; top: 340px; width: 40px; height: 40px; }
</style></head><body>
<input type="color" id="pick" value="#ff0000">
<div id="away"></div>
</body></html>"##;

/// Press `key` and route that frame, then let it go, reading the
/// frame the key went down in.
fn press_key(world: &mut World, key: &str, check: impl FnOnce(&World)) {
    hold_keys(world, &[key]);
    check(world);
    hold_keys(world, &[]);
}

/// The middle of `#pick`, which the user-agent sheet makes 50 by 27.
const ON_PICK: [f32; 2] = [45.0, 33.0];
const AWAY: [f32; 2] = [360.0, 360.0];
const INPUT: (UIEventId, UIEventPhase) = (UIEventId::Input, UIEventPhase::End);
const CHANGE: (UIEventId, UIEventPhase) = (UIEventId::Change, UIEventPhase::End);

fn page() -> (World, acacia_core::Entity, Entity) {
    let (world, canvas) = input_canvas(PAGE, 400, 400);
    let pick = node_index(&world, canvas, "#pick");
    (world, canvas, pick)
}

/// Lay the frame out, the popup included, as the frame after input does.
fn lay_out(world: &mut World) {
    acacia_ui_mount::systems::popup::ui_popup_state_system(world);
    settle_documents(world);
    ui_popup_placement_system(world);
    settle_documents(world);
}

fn open_for(world: &World, canvas: acacia_core::Entity) -> Option<Entity> {
    picker::open_owner(&canvas_state(world, canvas))
}

fn canvas_state(world: &World, canvas: acacia_core::Entity) -> acacia_ecs::Borrow<'_, MountedUIInstance> {
    acacia_ecs::Borrow::map(world.get_resource::<UIDocumentStore>().unwrap(), |store| {
        store.get(canvas).unwrap()
    })
}

fn value(world: &World, canvas: acacia_core::Entity, pick: Entity) -> String {
    let state = canvas_state(world, canvas);
    let views = UIWorldViews::new(world);
    picker::value(views.tree(&state), pick).to_owned()
}

/// Where the picker's colour area is, and how big.
fn area(world: &World, canvas: acacia_core::Entity) -> acacia_core::Rect {
    let state = canvas_state(world, canvas);
    let area = state
        .query_selector(world, r#"[part="area"]"#)
        .expect("the colour area");
    state.layout_rect(world, area).expect("the colour area is laid out")
}

#[test]
fn activating_a_color_input_opens_its_picker_and_activating_it_again_closes_it() {
    let (mut world, canvas, pick) = page();
    click_at(&mut world, ON_PICK);
    assert_eq!(open_for(&world, canvas), Some(pick));
    lay_out(&mut world);

    click_at(&mut world, ON_PICK);
    assert_eq!(
        open_for(&world, canvas),
        None,
        "a press on the input is no press away from its picker"
    );
    assert!(addressed(&world, CHANGE).is_empty(), "nothing was picked");
}

#[test]
fn a_drag_picks_with_input_events_and_a_press_away_commits_it_as_one_change() {
    let (mut world, canvas, pick) = page();
    click_at(&mut world, ON_PICK);
    lay_out(&mut world);
    let area = area(&world, canvas);

    press_at(
        &mut world,
        [area.x() + area.width() * 0.5, area.y() + area.height() * 0.25],
    );
    assert_eq!(value(&world, canvas, pick), "#bf6060");
    assert_eq!(addressed(&world, INPUT), [(canvas, pick)]);
    press_at(&mut world, [area.x() + area.width(), area.y()]);
    assert_eq!(value(&world, canvas, pick), "#ff0000");
    assert_eq!(
        addressed(&world, INPUT),
        [(canvas, pick)],
        "each move that picks is an input"
    );
    release_at(&mut world, [area.x() + area.width(), area.y()]);
    assert_eq!(
        open_for(&world, canvas),
        Some(pick),
        "a click inside the picker keeps it"
    );
    press_at(&mut world, [area.x() + 1.0, area.y() + area.height() - 1.0]);
    press_at(&mut world, [area.x() - 20.0, area.y() + area.height() + 20.0]);
    assert_eq!(
        value(&world, canvas, pick),
        "#000000",
        "a drag past the area holds to its edge"
    );
    release_at(&mut world, [area.x() - 20.0, area.y() + area.height() + 20.0]);
    assert!(
        addressed(&world, CHANGE).is_empty(),
        "nothing is committed while it is open"
    );

    press_at(&mut world, AWAY);
    assert_eq!(open_for(&world, canvas), None);
    assert_eq!(addressed(&world, CHANGE), [(canvas, pick)]);
    assert_eq!(value(&world, canvas, pick), "#000000");
}

#[test]
fn the_keys_step_the_colour_while_the_picker_is_open_and_escape_puts_it_back() {
    let (mut world, canvas, pick) = page();
    click_at(&mut world, ON_PICK);
    assert_eq!(focused(&world, canvas), Some(pick));

    press_key(&mut world, "ArrowLeft", |world| {
        assert_eq!(value(world, canvas, pick), "#ff0303");
        assert_eq!(addressed(world, INPUT), [(canvas, pick)]);
        assert_eq!(
            focused(world, canvas),
            Some(pick),
            "the arrows are the picker's while it is open"
        );
    });

    press_key(&mut world, "Escape", |world| {
        assert_eq!(open_for(world, canvas), None);
        assert_eq!(value(world, canvas, pick), "#ff0000");
        assert_eq!(
            addressed(world, INPUT),
            [(canvas, pick)],
            "putting the colour back is an input"
        );
        assert!(addressed(world, CHANGE).is_empty());
    });

    tap_key(&mut world, &[], "Enter");
    assert_eq!(open_for(&world, canvas), Some(pick), "Enter activates the input");
    tap_key(&mut world, &[], "PageUp");
    assert_eq!(value(&world, canvas, pick), "#ff2b00", "Page Up turns the hue");
    press_key(&mut world, "Enter", |world| {
        assert_eq!(open_for(world, canvas), None);
        assert_eq!(addressed(world, CHANGE), [(canvas, pick)]);
    });
}
