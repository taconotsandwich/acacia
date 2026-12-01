//! Transition and animation events: listener walk (`heard`) and
//! `UiPropertyBackend::publish_motion_events` delivery/suppression checks.

use super::*;

#[test]
fn a_listening_element_and_ancestors_receive_published_motion_events() {
    crate::test_support::systems::motion_events::listener_delivery_and_suppression();
}

#[test]
fn an_element_no_one_listens_to_publishes_no_movement_events() {
    let opacity_id = acacia_ui_style::longhand_id("opacity").unwrap();
    let (mut world, entity, [_, boxed, _]) = crate::test_support::systems::motion_events::moving("", "");
    assert_eq!(
        crate::test_support::systems::motion_events::publish_motion(
            &mut world,
            entity,
            boxed,
            acacia_ui_api::UiEventKey::transition(opacity_id, UiEventPhase::Start),
        ),
        []
    );
}
