use acacia_ui_controls::preview::{Context, Event, Preview};
pub(super) fn transition(
    state: crate::PreviewState,
    event: crate::PreviewEvent,
    context: crate::PreviewContext,
    x: f32,
    y: f32,
    factor: f32,
) -> crate::PreviewResult {
    let mut preview = Preview {
        identity: state.identity.to_string(),
        scale: state.scale,
        pan: [state.pan_x, state.pan_y],
        last: state.pressed.then_some([state.last_x, state.last_y]),
        dragged: state.dragged,
    };
    let context = Context {
        identity: &context.identity,
        viewport: [context.width, context.height],
        image: [context.image_width, context.image_height],
        selectable: context.selectable,
    };
    let event = match event {
        crate::PreviewEvent::Sync => Event::Sync,
        crate::PreviewEvent::Reset => Event::Reset,
        crate::PreviewEvent::Zoom => Event::Zoom(factor),
        crate::PreviewEvent::Press => Event::Press([x, y]),
        crate::PreviewEvent::Move => Event::Move([x, y]),
        crate::PreviewEvent::Release => Event::Release([x, y]),
        _ => Event::Cancel,
    };
    let pick = preview.transition(event, &context);
    let last = preview.last.unwrap_or_default();
    crate::PreviewResult {
        state: crate::PreviewState {
            identity: preview.identity.into(),
            scale: preview.scale,
            pan_x: preview.pan[0],
            pan_y: preview.pan[1],
            pressed: preview.last.is_some(),
            last_x: last[0],
            last_y: last[1],
            dragged: preview.dragged,
        },
        pick: pick.is_some(),
        x: pick.unwrap_or_default()[0],
        y: pick.unwrap_or_default()[1],
    }
}
