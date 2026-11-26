/// Report one pointer frame on the primary window the way a backend does: the
/// cursor sits at `position` and exactly `buttons` are held. Routing reads the
/// window's own pointer set, so this is what a test drives.
pub(in crate::systems) fn drive_window_pointer(world: &mut World, position: [f32; 2], buttons: &[&str]) {
    // A world with no window frames has no pointer to report: the clipboard
    // tests take the resource away to prove a field keeps text it cannot hand
    // over, and routing reads the frames the same way, through an option.
    let Some(frames) = world.get_resource_mut::<acacia_window::WindowInputFrames>() else {
        return;
    };
    frames.begin_frame();
    frames.drive_pointer(PRIMARY_WINDOW_ID, position, buttons);
}

/// [`drive_window_pointer`] plus wheel movement inside the same frame. The
/// wheel is a trackpad's pixel delta with the platform's sign: positive moves
/// the content right and down, which scrolls a box back towards its start. It
/// is reported as `Cancelled`, which puts a box where it goes at once rather
/// than gliding there.
pub(in crate::systems) fn drive_window_wheel(
    world: &mut World,
    position: [f32; 2],
    buttons: &[&str],
    wheel: [f32; 2],
) {
    let frames = world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(PRIMARY_WINDOW_ID, position, buttons);
    frames.drive_wheel(
        PRIMARY_WINDOW_ID,
        acacia_window::WindowWheel {
            unit: acacia_window::WindowWheelUnit::Pixels,
            phase: acacia_window::WindowWheelPhase::Cancelled,
            delta: wheel,
        },
    );
}
