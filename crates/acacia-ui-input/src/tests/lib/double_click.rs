//! `dblclick` follows the `click` of every second click of a streak the
//! platform's double-click limits allow, at the deepest element both clicks
//! of the pair landed in.

use super::*;
use acacia_ui_api::UIPointerButton;

const DOUBLE: (UIEventId, UIEventPhase) = (UIEventId::DoubleClick, UIEventPhase::End);
const CLICK: (UIEventId, UIEventPhase) = (UIEventId::Click, UIEventPhase::End);

const DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#pair { position: absolute; left: 0; top: 0; width: 8px; height: 20px; }
#a, #b { position: absolute; top: 0; width: 4px; height: 20px; }
#a { left: 0; } #b { left: 4px; }
#far { position: absolute; left: 100px; top: 0; width: 40px; height: 20px; }
</style></head><body><div id="pair"><div id="a"></div><div id="b"></div></div>
<button id="far"></button></body></html>"#;

/// On `#far`.
const ON_FAR: [f32; 2] = [110.0, 10.0];

fn page() -> (World, acacia_core::Entity) {
    let (mut world, entity) = input_canvas(DOC, 200, 100);
    world.insert_resource(acacia_app::engine::TimeState::new().into_time());
    (world, entity)
}

fn later(world: &mut World, millis: u64) {
    acacia_app::engine::TimeState::of_mut(&mut world.resource_mut::<acacia_app::Time>())
        .advance_before_schedule(std::time::Duration::from_millis(millis));
}

/// Press at `at` `millis` after the frame before, and let go `millis` later.
fn click(world: &mut World, millis: u64, at: [f32; 2]) {
    for buttons in [&["LeftButton"][..], &[][..]] {
        later(world, millis);
        report_pointer(world, PRIMARY_WINDOW_ID, at, buttons);
    }
}

/// The facts this frame's `dblclick` carried.
fn double_facts(world: &World) -> acacia_ui_api::UIPointerFacts {
    let queue = world.resource::<acacia_events::EngineEventQueue>();
    let actions = queue.current_frame_ui_actions();
    let record = actions
        .iter()
        .find(|record| record.event.what() == DOUBLE)
        .unwrap_or_else(|| panic!("dblclick expected, got {:?}", frame_kinds(world)));
    match record.event.payload.data() {
        UIActionPayloadData::Pointer(facts) => *facts,
        other => panic!("dblclick carries pointer facts, got {other:?}"),
    }
}

#[test]
fn every_second_click_of_a_streak_reports_dblclick_after_its_click() {
    let (mut world, entity) = page();
    let far = node_index(&world, entity, "#far");
    for count in 1..=4u32 {
        click(&mut world, 100, ON_FAR);
        if count % 2 == 1 {
            assert!(addressed(&world, DOUBLE).is_empty(), "click {count}");
            continue;
        }
        assert_eq!(addressed(&world, DOUBLE), [(entity, far)], "click {count}");
        let kinds = frame_kinds(&world);
        let clicked = kinds.iter().position(|kind| *kind == CLICK).unwrap();
        let doubled = kinds.iter().position(|kind| *kind == DOUBLE).unwrap();
        assert!(clicked < doubled, "the click comes first: {kinds:?}");
        let facts = double_facts(&world);
        assert_eq!((facts.button, facts.click_count), (UIPointerButton::Primary, count));
    }

    // Clicks further apart than the platform's interval start over each time.
    for _ in 0..2 {
        click(&mut world, 600, ON_FAR);
        assert_eq!(addressed(&world, CLICK), [(entity, far)]);
        assert!(addressed(&world, DOUBLE).is_empty());
    }
}

#[test]
fn a_pair_split_across_two_elements_reports_dblclick_where_they_meet() {
    let (mut world, entity) = page();
    let (pair, a, b) = (
        node_index(&world, entity, "#pair"),
        node_index(&world, entity, "#a"),
        node_index(&world, entity, "#b"),
    );
    click(&mut world, 100, [2.0, 10.0]);
    assert_eq!(addressed(&world, CLICK), [(entity, a)]);
    click(&mut world, 100, [6.0, 10.0]);
    assert_eq!(addressed(&world, CLICK), [(entity, b)]);
    assert_eq!(addressed(&world, DOUBLE), [(entity, pair)]);
}

#[test]
fn a_second_tap_reports_dblclick_too() {
    let (mut world, entity) = page();
    let far = node_index(&world, entity, "#far");
    for doubled in [false, true] {
        for touching in [true, false] {
            later(&mut world, 100);
            drive_contacts(&mut world, &[(1, ON_FAR, touching)]);
            route_frame(&mut world);
        }
        assert_eq!(addressed(&world, CLICK), [(entity, far)]);
        let expected = if doubled { vec![(entity, far)] } else { Vec::new() };
        assert_eq!(addressed(&world, DOUBLE), expected);
    }
    assert_eq!(double_facts(&world).pointer_type, acacia_ui_api::UIPointerType::Touch);
}
