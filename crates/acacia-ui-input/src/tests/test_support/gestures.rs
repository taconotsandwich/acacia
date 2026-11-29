/// Route one frame of whatever the window is holding, publishing into an action
/// frame of its own so a test reads exactly what this frame decided.
pub fn route_frame(world: &mut World) {
    world.resource_mut::<UiActionStream>().begin_frame();
    ui_input_system(world);
}
