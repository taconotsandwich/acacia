use super::frame::{read_pointer_frames, KeyboardFrame, PointerFrames};
use super::system::WindowAnswer;
use super::*;

pub(super) struct InputStep<'a> {
    pub pointers: &'a PointerFrames,
    pub keyboard: &'a KeyboardFrame,
    pub takes_keys: bool,
}

/// Button edges retain arrival order even when several clicks arrive before
/// the next engine update. Each release finishes its capture before the next
/// press is hit-tested, and keyboard/text input is consumed only once.
pub(super) fn route_window(
    world: &World,
    context: &UiFrameContext,
    window: WindowId,
    canvases: &[acacia_core::Entity],
    now: f64,
) -> Option<WindowAnswer> {
    let keyboard = super::keyboard::read_keyboard_frame(world, window)?;
    let steps = read_pointer_frames(world, window, context.window_scale(window))?;
    if super::cancel::focus_lost(world, window) {
        super::cancel::keyboard(world, canvases);
    }
    let mut answer: Option<WindowAnswer> = None;
    for (index, pointers) in steps.iter().enumerate() {
        let mut routed = super::dispatch::route_step(
            world,
            context,
            window,
            canvases,
            now,
            InputStep {
                pointers,
                keyboard: &keyboard,
                takes_keys: index + 1 == steps.len(),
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
    let mut stream = resources.borrow_mut::<UiActionStream>();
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
    focus::settle_window_owner(
        &mut store,
        stream.as_deref_mut(),
        answer.window,
        canvases,
        answer.focus_took,
        modifiers,
    );
}
