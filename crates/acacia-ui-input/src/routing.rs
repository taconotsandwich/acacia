use super::frame::{KeyboardFrame, PointerFrames, read_pointer_frames};
use super::system::WindowAnswer;
use super::*;

pub(super) struct InputStep<'a> {
    pub pointers: &'a PointerFrames,
    pub keyboard: &'a KeyboardFrame,
    pub takes_keys: bool,
}

/// Button edges, key presses and text retain arrival order even when several
/// arrive before the next engine update. Each release finishes its capture
/// before the next press is hit-tested. A key or text that came before a
/// button edge is a step of its own with the pointers at rest as they were
/// before that edge, so it reaches what had focus then. The last pointer step
/// takes the first key that came after every edge, and every later key is a
/// step of its own with the pointers at rest, so focus a press moved is where
/// the text after it goes.
pub(super) fn route_window(
    world: &World,
    context: &UiFrameContext,
    window: WindowId,
    canvases: &[acacia_core::Entity],
    time: Option<&acacia_app::Time>,
) -> Option<WindowAnswer> {
    let keys = super::keyboard::read_keyboard_frames(world, window)?;
    let (start, steps) = read_pointer_frames(world, window, context.window_scale(window))?;
    if super::cancel::focus_lost(world, window) {
        super::cancel::keyboard(world, canvases);
    }
    // A pointer step that takes no keys still reads a keyboard step's
    // modifiers.
    let first_keys = keys.first()?;
    // The pointers at rest before each step, and after the last.
    let rests: Vec<PointerFrames> = std::iter::once(start)
        .chain(steps.iter().map(PointerFrames::at_rest))
        .collect();
    let mut keys = keys.iter().peekable();
    let mut order: Vec<(&PointerFrames, &KeyboardFrame, bool)> = Vec::new();
    for (pointers, before) in steps.iter().zip(&rests) {
        match pointers.edge() {
            Some(edge) => {
                while let Some(keyboard) = keys.next_if(|next| next.pointer_sequence <= edge) {
                    order.push((before, keyboard, true));
                }
                order.push((pointers, first_keys, false));
            }
            None => match keys.next() {
                Some(keyboard) => order.push((pointers, keyboard, true)),
                None => order.push((pointers, first_keys, false)),
            },
        }
    }
    let after = rests.last()?;
    order.extend(keys.map(|keyboard| (after, keyboard, true)));
    let mut answer: Option<WindowAnswer> = None;
    for (pointers, keyboard, takes_keys) in order {
        let mut routed = super::dispatch::route_step(
            world,
            context,
            window,
            canvases,
            time,
            InputStep {
                pointers,
                keyboard,
                takes_keys,
            },
        )?;
        finish_step(world, canvases, &routed, keyboard.modifiers);
        // Content an earlier step moved under a pointer stays the frame's to
        // report.
        routed.hover_stale |= answer.as_ref().is_some_and(|earlier| earlier.hover_stale);
        answer = Some(routed);
    }
    answer
}

fn finish_step(
    world: &World,
    canvases: &[acacia_core::Entity],
    answer: &WindowAnswer,
    modifiers: acacia_ui_api::UiActionModifiers,
) {
    let resources = world.resources();
    let mut stream_queue = resources.borrow_mut::<acacia_events::EngineEventQueue>();
    let mut stream = stream_queue
        .as_deref_mut()
        .map(acacia_ui_mount::action_events::UiActionSink::new);
    let Some(mut store) = resources.borrow_mut::<UiDocumentStore>() else {
        return;
    };
    if let Some(mut captures) = resources.borrow_mut::<UiPointerCapture>() {
        captures.retain(|window, pointer, capture| {
            window != answer.window
                || (answer.held.contains(&pointer)
                    && store
                        .get(capture.canvas)
                        .is_some_and(|state| node_accepts_input(state, capture.node)))
        });
    }
    focus::settle::settle_window_owner(
        &mut store,
        stream.as_mut(),
        answer.window,
        canvases,
        answer.focus_took,
        modifiers,
    );
}
