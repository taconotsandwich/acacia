// -----------------------------------------------------------------------
// Tap, pan and pinch.
//
// A finger is not a mouse: the same contact may turn out to be a tap, the
// start of a pan, or one half of a pinch, and only its travel says which. These
// cover what the recognizer decides, what the authored `touch-action` lets it
// decide, and what each decision publishes.
// -----------------------------------------------------------------------

/// The kinds this frame published, in order.
pub fn frame_kinds(world: &World) -> Vec<(UIEventId, UIEventPhase)> {
    world
        .resource::<acacia_events::EngineEventQueue>()
        .current_frame_ui_actions()
        .iter()
        .map(|record| record.event.what())
        .collect()
}
