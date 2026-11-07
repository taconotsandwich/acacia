use super::{PendingInput, TestCommand, queue_pending, window_id};
use acacia_ecs::{Resource, World};
use acacia_input::injection::PendingInputEvent;
use acacia_window::{
    PRIMARY_WINDOW_ID, WindowEvent, WindowEventKind, WindowEvents, WindowId, WindowInputFrames,
    WindowPointerId, Windows, injection::window_events,
};
use std::collections::BTreeMap;

#[derive(Default)]
struct WindowInput {
    pending: BTreeMap<WindowId, PendingInput>,
    events: Vec<WindowEvent>,
    primary_reported: usize,
}
impl Resource for WindowInput {}

impl WindowInput {
    fn primary(&mut self, pending: &PendingInput) {
        self.events.extend(window_events(
            PRIMARY_WINDOW_ID,
            &pending.events()[self.primary_reported..],
        ));
        self.primary_reported = pending.events().len();
    }

    fn release(&mut self, primary: &mut PendingInput, id: WindowId) {
        let (start, pending) = if id.is_primary() {
            (self.primary_reported, primary)
        } else if let Some(pending) = self.pending.get_mut(&id) {
            (pending.events().len(), pending)
        } else {
            return;
        };
        pending.release_all();
        let released: Vec<WindowEvent> = window_events(id, &pending.events()[start..]).collect();
        let position = pending.pointer_position();
        if id.is_primary() {
            self.primary_reported = pending.events().len();
        }
        // A window keeps a press held through focus loss, so a plain release
        // would land on what the pointer is over and finish its click. The
        // press ends outside instead, as the window ends one the platform may
        // never release, and the pointer then reports where it still is.
        let ends_press = released.iter().any(|event| {
            matches!(
                event.kind,
                WindowEventKind::PointerButton { pressed: false, .. }
            )
        });
        if ends_press {
            self.events.push(WindowEvent {
                id,
                kind: WindowEventKind::PointerLeft {
                    pointer: WindowPointerId::MOUSE,
                    ends_press,
                },
            });
        }
        self.events.extend(released);
        if let Some(position) = position.filter(|_| ends_press) {
            self.events
                .extend(window_events(id, &[PendingInputEvent::Pointer(position)]));
        }
    }
}

pub(super) fn queue(
    world: &mut World,
    primary: &mut PendingInput,
    command: &TestCommand,
) -> Result<(), String> {
    if window_id(command) == 0
        && !matches!(command, TestCommand::Window { .. })
        && world.get_resource::<WindowInputFrames>().is_none()
        && world.get_resource::<WindowInput>().is_none()
    {
        return queue_pending(world, primary, command);
    }
    let mut input = world.remove_resource::<WindowInput>().unwrap_or_default();
    input.primary(primary);
    let result = queue_inner(world, &mut input, primary, command);
    world.insert_resource(input);
    result
}

fn queue_inner(
    world: &mut World,
    input: &mut WindowInput,
    primary: &mut PendingInput,
    command: &TestCommand,
) -> Result<(), String> {
    if let TestCommand::Window { window, action, .. } = command {
        for event in crate::windows::action(world, window, action)? {
            if matches!(event.kind, WindowEventKind::Focused(false))
                || (matches!(event.kind, WindowEventKind::CloseRequested)
                    && world
                        .resource::<Windows>()
                        .get(event.id)
                        .is_none_or(|state| state.close_requested))
            {
                input.release(primary, event.id);
            }
            input.events.push(event);
        }
        return Ok(());
    }
    if matches!(command, TestCommand::ReleaseAll) {
        input.release(primary, PRIMARY_WINDOW_ID);
        for id in input.pending.keys().copied().collect::<Vec<_>>() {
            input.release(primary, id);
        }
        return Ok(());
    }
    let id = WindowId(window_id(command));
    match world.get_resource::<Windows>() {
        Some(windows) => {
            if windows.get(id).is_none_or(|state| state.close_requested) {
                return Err(format!("test window {} is not open", id.0));
            }
        }
        _ => {
            if !id.is_primary() {
                return Err(format!("test window {} is not open", id.0));
            }
        }
    }
    if id.is_primary() {
        queue_pending(world, primary, command)?;
        input.primary(primary);
    } else {
        let pending = input.pending.entry(id).or_default();
        let start = pending.events().len();
        queue_pending(world, pending, command)?;
        input
            .events
            .extend(window_events(id, &pending.events()[start..]));
    }
    Ok(())
}

pub fn report_frame(world: &mut World, primary: &PendingInput) {
    let mut input = world.remove_resource::<WindowInput>().unwrap_or_default();
    input.primary(primary);
    let backend_events = world
        .get_resource_mut::<WindowEvents>()
        .map(|events| std::mem::take(&mut events.queue))
        .unwrap_or_default();
    if let Some(frames) = world.get_resource_mut::<WindowInputFrames>() {
        frames.begin_frame();
        for event in backend_events.into_iter().chain(input.events.drain(..)) {
            frames.ingest(&event);
        }
    }
    input.events.clear();
    input.primary_reported = 0;
    for pending in input.pending.values_mut() {
        pending.finish_frame();
    }
    if let Some(windows) = world.get_resource::<Windows>() {
        input.pending.retain(|id, _| windows.contains(*id));
    }
    world.insert_resource(input);
}
