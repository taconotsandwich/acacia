use super::system::WindowAnswer;
use super::*;

pub(super) struct RoutedFrame<'a> {
    pub(super) canvas: acacia_core::Entity,
    pub(super) window: WindowId,
    pub(super) modifiers: UIActionModifiers,
    pub(super) pointers: &'a [UIInputPointerFrame],
    pub(super) positions: &'a [Option<[f32; 2]>],
    pub(super) targets: &'a [Option<u32>],
}

impl<'a> RoutedFrame<'a> {
    pub(super) fn pointer(&self, pointer: UIPointerId) -> Option<UIInputPointerFrame> {
        self.pointers.iter().find(|frame| frame.pointer == pointer).copied()
    }

    pub(super) fn position(&self, pointer: UIPointerId) -> Option<[f32; 2]> {
        self.pointers
            .iter()
            .position(|frame| frame.pointer == pointer)
            .and_then(|index| self.positions.get(index).copied().flatten())
    }

    pub(super) fn target(&self, pointer: UIPointerId) -> Option<u32> {
        self.pointers
            .iter()
            .position(|frame| frame.pointer == pointer)
            .and_then(|index| self.targets.get(index).copied().flatten())
    }
}

pub(super) struct InputStep<'a> {
    pub pointers: &'a UIInputPointerStep,
    pub keyboard: &'a UIInputKeyStep,
    pub takes_keys: bool,
    pub active_device_kind: acacia_input::ui_bridge::InputDeviceKind,
}

/// Routes ordered pointer and key steps from [`UIInputWindowFrame`] across
/// `canvases`.
pub(super) fn route_window(
    world: &mut World,
    window: WindowId,
    canvases: &[acacia_core::Entity],
    frame: &UIInputWindowFrame,
) -> Option<WindowAnswer> {
    if frame.focus_lost {
        super::cancel::keyboard(world, canvases);
    }
    let first_keys = frame.key_steps.first()?;
    let rests: Vec<UIInputPointerStep> = std::iter::once(frame.start.clone())
        .chain(frame.pointer_steps.iter().map(UIInputPointerStep::at_rest))
        .collect();
    let mut keys = frame.key_steps.iter().peekable();
    let mut order: Vec<(&UIInputPointerStep, &UIInputKeyStep, bool)> = Vec::new();
    for (pointers, before) in frame.pointer_steps.iter().zip(&rests) {
        match pointers.edge {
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
        let keyboard = if takes_keys {
            super::dispatch::key_defaults(world, window, canvases, keyboard)
        } else {
            std::borrow::Cow::Borrowed(keyboard)
        };
        let mut routed = {
            let context = ui_frame_context(world);
            let time = world.get_resource::<acacia_app::Time>();
            let mut gestures = super::frame_builder::GestureHost::borrow(world)?;
            super::dispatch::route_step(
                world,
                &context,
                window,
                canvases,
                time.as_deref(),
                InputStep {
                    pointers,
                    keyboard: &keyboard,
                    takes_keys,
                    active_device_kind: frame.active_device_kind,
                },
                &mut gestures,
            )?
        };
        finish_step(world, canvases, &routed, keyboard.modifiers);
        super::ui_event_dispatch_system(world);
        if let Some(earlier) = answer {
            routed.hover_stale |= earlier.hover_stale;
            routed.cancel_unconsumed |= earlier.cancel_unconsumed;
            let mut merged_keys = earlier.osk_keys;
            merged_keys.extend(routed.osk_keys);
            routed.osk_keys = merged_keys;
            if routed.osk_open.is_none() {
                routed.osk_open = earlier.osk_open;
            }
        }
        answer = Some(routed);
    }
    answer
}

fn finish_step(world: &World, canvases: &[acacia_core::Entity], answer: &WindowAnswer, modifiers: UIActionModifiers) {
    let resources = world.resources();
    let mut stream_queue = resources.borrow_mut::<acacia_events::EngineEventQueue>();
    let mut stream = stream_queue
        .as_deref_mut()
        .map(acacia_ui_mount::action_events::UIActionSink::new);
    let Some(mut store) = resources.borrow_mut::<UIDocumentStore>() else {
        return;
    };
    if let Some(mut captures) = resources.borrow_mut::<UIPointerCapture>() {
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
