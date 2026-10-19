use super::*;
use acacia_editor_host::{
    game_view_metrics::panel_point_to_buffer_px, viewport_input::ViewportPointer,
};
use acacia_ui_api::{UiActionModifiers, UiActionPayloadData, UiPointerButton};

pub(super) fn handle(
    view: View,
    event: &UiActionEvent,
    snapshot: &UiPresentationSnapshot,
    session: &SessionHandle,
) -> Option<Result<(), String>> {
    if !matches!(
        event.kind(),
        UiActionKind::PointerDown | UiActionKind::PointerMove | UiActionKind::PointerUp
    ) {
        return None;
    }
    let Some(UiActionPayloadData::Pointer(pointer)) = event.payload() else {
        return None;
    };
    let rect = snapshot.element(event.source())?.rect.get()?;
    let kind = event.kind();
    let modifiers = event.modifiers();
    let button = match pointer.button {
        UiPointerButton::Primary => "left",
        UiPointerButton::Secondary => "right",
        UiPointerButton::Auxiliary => "middle",
        UiPointerButton::Back => "back",
        UiPointerButton::Forward => "forward",
        UiPointerButton::None => "",
    };
    let position = [pointer.window_x - rect.x, pointer.window_y - rect.y];
    Some(
        session
            .with_services(move |services| {
                let render = services.render();
                let size = match view {
                    View::World => render.viewport_size(),
                    View::Game => render.game_view_size(),
                };
                let (x, y) = panel_point_to_buffer_px(
                    rect.width.get(),
                    rect.height.get(),
                    1.0,
                    size.0,
                    size.1,
                    position[0],
                    position[1],
                );
                let mut session = services.session().borrow_mut();
                let mut input = services.viewport_input().borrow_mut();
                if view == View::Game {
                    let edge = match kind {
                        UiActionKind::PointerDown => Some((button, "down")),
                        UiActionKind::PointerUp => Some((button, "up")),
                        _ => None,
                    };
                    input.forward_game_pointer(&mut session, [x, y], edge);
                    return Ok(());
                }
                let result = if kind == UiActionKind::PointerMove {
                    input.move_pointer(&mut session, render, position, [x, y])
                } else {
                    input.pointer_event(
                        &mut session,
                        render,
                        ViewportPointer {
                            button,
                            pressed: kind == UiActionKind::PointerDown,
                            cancelled: false,
                            alt: modifiers.contains(UiActionModifiers::ALT),
                            additive: modifiers.contains(UiActionModifiers::SHIFT)
                                || modifiers.contains(UiActionModifiers::CONTROL),
                            position,
                            buffer_position: [x, y],
                        },
                    )
                };
                if let Some(result) = result {
                    render.refresh_editor(&mut session, &result.refresh_hints);
                    crate::actions::result(result)
                } else {
                    Ok(())
                }
            })
            .unwrap_or_else(|| Err("Editor viewport services are unavailable".into())),
    )
}
