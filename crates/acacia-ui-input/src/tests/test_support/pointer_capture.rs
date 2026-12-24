// What a pressed pointer is bound to. A press binds the pointer to the element
// it landed on, and until it lifts that element hears everything the pointer
// does, wherever it travels -- while no other canvas is offered the pointer at
// all. Binding is per pointer, so two contacts hold two elements at once.

/// Report `window`'s cursor at `position` holding exactly `buttons`, and route
/// that frame into an action frame of its own, so a test reads exactly what
/// this frame decided.
pub fn report_pointer(
    world: &mut World,
    window: acacia_window::WindowId,
    position: [f32; 2],
    buttons: &[&str],
) {
    let mut frames = world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(window, position, buttons);
    route_frame(world);
}

/// The canvas and element each of this frame's changes of `property` was
/// addressed to, in the order they were published.
pub fn addressed_change(world: &World, property: UIPropertyId) -> Vec<(acacia_core::Entity, Entity)> {
    world
        .resource::<acacia_events::EngineEventQueue>()
        .current_frame_ui_actions()
        .iter()
        .filter(|record| record.event.changed() == Some(property))
        .map(|record| (record.canvas, record.node))
        .collect()
}

/// The canvas and element each of this frame's actions of `kind` was addressed
/// to, in the order they were published.
pub(crate) fn addressed(world: &World, kind: (UIEventId, UIEventPhase)) -> Vec<(acacia_core::Entity, Entity)> {
    world
        .resource::<acacia_events::EngineEventQueue>()
        .current_frame_ui_actions()
        .iter()
        .filter(|record| record.event.what() == kind)
        .map(|record| (record.canvas, record.node))
        .collect()
}
