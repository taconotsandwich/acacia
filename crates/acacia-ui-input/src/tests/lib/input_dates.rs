// A date-like input edits its value one segment at a time from the keyboard,
// and picks it in its picker with the arrows and Enter or with a click on a
// cell. Every edit that changes the value is `input` then `change` at the
// input.

use super::*;
use acacia_ui_api::{UIEventId, UIEventPhase};
use acacia_ui_mount::systems::controls::picker;
use acacia_window::PRIMARY_WINDOW_ID;

const PAGE: &str = r##"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#day { position: absolute; left: 20px; top: 20px; width: 140px; }
#clock { position: absolute; left: 20px; top: 300px; width: 140px; }
</style></head><body>
<input type="date" id="day" value="2024-05-17" min="2024-05-10">
<input type="time" id="clock" value="09:30" step="900">
</body></html>"##;

const ON_DAY: [f32; 2] = [60.0, 32.0];
const INPUT: (UIEventId, UIEventPhase) = (UIEventId::Input, UIEventPhase::End);
const CHANGE: (UIEventId, UIEventPhase) = (UIEventId::Change, UIEventPhase::End);

fn page() -> (World, acacia_core::Entity, Entity, Entity) {
    let (world, canvas) = input_canvas(PAGE, 400, 400);
    let day = node_index(&world, canvas, "#day");
    let clock = node_index(&world, canvas, "#clock");
    (world, canvas, day, clock)
}

/// Lay the frame out, the popup included, as the frame after input does.
fn lay_out(world: &mut World) {
    acacia_ui_mount::systems::popup::ui_popup_state_system(world);
    settle_documents(world);
    ui_popup_placement_system(world);
    settle_documents(world);
}

fn canvas_state(world: &World, canvas: acacia_core::Entity) -> acacia_ecs::Borrow<'_, MountedUIInstance> {
    acacia_ecs::Borrow::map(world.get_resource::<UIDocumentStore>().unwrap(), |store| {
        store.get(canvas).unwrap()
    })
}

fn open_for(world: &World, canvas: acacia_core::Entity) -> Option<Entity> {
    picker::open_owner(&canvas_state(world, canvas))
}

fn value(world: &World, canvas: acacia_core::Entity, input: Entity) -> String {
    let state = canvas_state(world, canvas);
    let views = UIWorldViews::new(world);
    picker::value(views.tree(&state), input).to_owned()
}

fn face(world: &World, canvas: acacia_core::Entity, input: Entity) -> String {
    canvas_state(world, canvas).text_at(world, input).unwrap_or_default()
}

/// The middle of the cell of the picker part `part` whose `data-value` is
/// `value`.
fn centre_of(world: &World, canvas: acacia_core::Entity, part: &str, value: &str) -> [f32; 2] {
    let state = canvas_state(world, canvas);
    let views = UIWorldViews::new(world);
    let view = views.tree(&state);
    let grid = view.query_selector(&format!(r#"[part="{part}"]"#)).expect(part);
    let cell = view
        .children(grid)
        .iter()
        .copied()
        .find(|&cell| view.value(cell, "data-value") == Some(value))
        .expect(value);
    let rect = state.layout_rect(world, cell).expect("the cell is laid out");
    [rect.x() + rect.width() * 0.5, rect.y() + rect.height() * 0.5]
}

/// Commit `text` to the window in a frame of its own.
fn type_in(world: &mut World, text: &str) {
    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    type_text(world, PRIMARY_WINDOW_ID, text);
}

/// Press `key` with `held` down and route that frame, reading it, then let
/// the key go.
fn press_key(world: &mut World, held: &[&str], key: &str, check: impl FnOnce(&World)) {
    let mut down = held.to_vec();
    down.push(key);
    hold_keys(world, &down);
    check(world);
    hold_keys(world, held);
}

#[test]
fn the_keys_move_between_segments_and_step_type_and_empty_the_focused_one() {
    let (mut world, canvas, day, _) = page();
    tab_key(&mut world);
    assert_eq!(focused(&world, canvas), Some(day));

    type_in(&mut world, "2025");
    assert_eq!(value(&world, canvas, day), "2025-05-17");
    assert_eq!(addressed(&world, INPUT), [(canvas, day)]);
    assert_eq!(addressed(&world, CHANGE), [(canvas, day)]);

    // Four digits fill the year, so the month is the focused segment now.
    press_key(&mut world, &[], "ArrowRight", |world| {
        assert!(addressed(world, INPUT).is_empty(), "moving between segments is no edit");
        assert_eq!(focused(world, canvas), Some(day), "the arrows are the input's");
    });
    press_key(&mut world, &[], "ArrowUp", |world| {
        assert_eq!(value(world, canvas, day), "2025-05-18");
        assert_eq!(addressed(world, INPUT), [(canvas, day)]);
        assert_eq!(addressed(world, CHANGE), [(canvas, day)]);
    });
    tap_key(&mut world, &[], "ArrowLeft");
    press_key(&mut world, &[], "Backspace", |world| {
        assert_eq!(value(world, canvas, day), "");
        assert_eq!(face(world, canvas, day), "2025-mm-18");
        assert_eq!(addressed(world, CHANGE), [(canvas, day)]);
    });
    type_in(&mut world, "1");
    assert_eq!(value(&world, canvas, day), "2025-01-18", "January is a whole month");
    type_in(&mut world, "x");
    assert!(addressed(&world, INPUT).is_empty(), "a letter is no digit");
    assert_eq!(face(&world, canvas, day), "2025-01-18");
}

#[test]
fn alt_down_opens_the_calendar_and_the_keys_pick_in_it() {
    let (mut world, canvas, day, _) = page();
    tab_key(&mut world);
    tap_key(&mut world, &["AltLeft"], "ArrowDown");
    assert_eq!(open_for(&world, canvas), Some(day));
    assert_eq!(focused(&world, canvas), Some(day), "the input keeps focus");

    press_key(&mut world, &[], "ArrowDown", |world| {
        assert!(
            addressed(world, INPUT).is_empty(),
            "moving in the calendar picks nothing"
        );
    });
    tap_key(&mut world, &[], "ArrowRight");
    tap_key(&mut world, &[], "PageDown");
    assert_eq!(value(&world, canvas, day), "2024-05-17");
    press_key(&mut world, &[], "Enter", |world| {
        assert_eq!(
            value(world, canvas, day),
            "2024-06-25",
            "a week on, a day on and a month on"
        );
        assert_eq!(addressed(world, INPUT), [(canvas, day)]);
        assert_eq!(addressed(world, CHANGE), [(canvas, day)]);
        assert_eq!(open_for(world, canvas), None, "Enter picks and closes");
    });

    tap_key(&mut world, &["AltLeft"], "ArrowDown");
    assert_eq!(open_for(&world, canvas), Some(day));
    tap_key(&mut world, &["AltLeft"], "ArrowUp");
    assert_eq!(open_for(&world, canvas), None, "Alt with Up closes it");
}

#[test]
fn a_click_opens_the_picker_and_a_click_on_a_cell_picks_it() {
    let (mut world, canvas, day, clock) = page();
    click_at(&mut world, ON_DAY);
    assert_eq!(open_for(&world, canvas), Some(day));
    lay_out(&mut world);

    let before_min = centre_of(&world, canvas, "grid", "2024-05-09");
    click_at(&mut world, before_min);
    assert_eq!(open_for(&world, canvas), Some(day), "a day before min cannot be picked");
    assert_eq!(value(&world, canvas, day), "2024-05-17");

    let twentieth = centre_of(&world, canvas, "grid", "2024-05-20");
    press_at(&mut world, twentieth);
    release_at(&mut world, twentieth);
    assert_eq!(value(&world, canvas, day), "2024-05-20");
    assert_eq!(addressed(&world, INPUT), [(canvas, day)]);
    assert_eq!(addressed(&world, CHANGE), [(canvas, day)]);
    assert_eq!(open_for(&world, canvas), None, "a picked day closes the calendar");

    let on_clock = {
        let state = canvas_state(&world, canvas);
        let rect = state.layout_rect(&world, clock).unwrap();
        [rect.x() + 20.0, rect.y() + rect.height() * 0.5]
    };
    click_at(&mut world, on_clock);
    assert_eq!(open_for(&world, canvas), Some(clock));
    lay_out(&mut world);
    let fourteen = centre_of(&world, canvas, "hours", "14");
    press_at(&mut world, fourteen);
    release_at(&mut world, fourteen);
    assert_eq!(value(&world, canvas, clock), "14:30");
    assert_eq!(addressed(&world, CHANGE), [(canvas, clock)]);
    assert_eq!(
        open_for(&world, canvas),
        Some(clock),
        "a time stays open to pick its minutes"
    );
}
