pub fn text_event_frame(
    world: &mut World,
    position: [f32; 2],
    events: impl IntoIterator<Item = acacia_window::WindowTextEvent>,
) {
    drive_window_pointer(world, position, &[]);
    {
        for event in events {
            window_text(world, PRIMARY_WINDOW_ID, event);
        }
    }
    ui_input_system(world);
}
