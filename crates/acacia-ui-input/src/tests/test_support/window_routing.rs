/// Press and release `window`'s pointer at `position`, which is what seats
/// focus in the field it lands on.
pub fn click_on(world: &mut World, window: acacia_window::WindowId, position: [f32; 2]) {
    pointer_on(world, window, position, &["LeftButton"]);
    pointer_on(world, window, position, &[]);
}

/// Commit text to the window that reported it, with no pointer movement.
pub fn type_text(world: &mut World, window: acacia_window::WindowId, text: &str) {
    world
        .resource_mut::<acacia_window::WindowInputFrames>()
        .begin_frame();
    window_text(
        world,
        window,
        acacia_window::WindowTextEvent::Committed(text.to_owned()),
    );
    step_ui_input(world);
}

/// Report exactly these held keys to one window, preserving the current frame.
pub fn window_keys(world: &mut World, window: acacia_window::WindowId, keys: &[&str]) {
    let Some(mut frames) = world.get_resource_mut::<acacia_window::WindowInputFrames>() else {
        return;
    };
    let desired: Vec<String> = keys.iter().map(|key| format!("Keyboard/{key}")).collect();
    let held: Vec<String> = frames
        .get(window)
        .into_iter()
        .flat_map(|frame| frame.keys_held())
        .map(str::to_owned)
        .collect();
    // A key already down is not reported again: a second press of a held key
    // is its auto-repeat.
    let releasing = held.iter().filter(|path| !desired.contains(path));
    let pressing = desired.iter().filter(|path| !held.contains(path));
    for (control_path, pressed) in releasing
        .map(|path| (path.clone(), false))
        .chain(pressing.map(|path| (path.clone(), true)))
    {
        frames.ingest(&acacia_window::WindowEvent {
            id: window,
            kind: acacia_window::WindowEventKind::KeyboardInput {
                control_path,
                pressed,
            },
        });
    }
}

/// Report one frame in which `window`'s cursor sits at `position` holding
/// exactly `buttons`, and route it. Every other window keeps the pointer it
/// was already holding, the way retained platform frames do.
pub(crate) fn pointer_on(
    world: &mut World,
    window: acacia_window::WindowId,
    position: [f32; 2],
    buttons: &[&str],
) {
    let mut frames = world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(window, position, buttons);
    step_ui_input(world);
}

pub(crate) fn window_text(
    world: &mut World,
    window: acacia_window::WindowId,
    event: acacia_window::WindowTextEvent,
) {
    world
        .resource_mut::<acacia_window::WindowInputFrames>()
        .ingest(&acacia_window::WindowEvent {
            id: window,
            kind: acacia_window::WindowEventKind::Text(event),
        });
}
