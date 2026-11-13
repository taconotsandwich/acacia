use super::*;
use acacia_editor_host::{
    game_view_metrics::panel_point_to_buffer_px,
    managed_editor::ToolModifiers,
    viewport_input::{WorldPointer, WorldPointerPhase},
};
use acacia_ui_api::{UiActionModifiers, UiActionPayloadData, UiPointerButton};

pub(super) fn handle(
    view: View,
    event: &UiActionEvent,
    snapshot: &UiPresentationSnapshot,
    session: &SessionHandle,
) -> Option<Result<(), String>> {
    if !matches!(
        event.what(),
        (UiEventId::Press, UiEventPhase::Start)
            | (UiEventId::Hover, UiEventPhase::Update)
            | (UiEventId::Press, UiEventPhase::End)
    ) {
        return None;
    }
    let Some(UiActionPayloadData::Pointer(pointer)) = event.payload() else {
        return None;
    };
    let rect = snapshot.element(event.source())?.rect.get()?;
    let kind = event.what();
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
                    View::Game => render.game_view_frame_size(&services.session().borrow()),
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
                if view == View::Game {
                    let edge = match kind {
                        (UiEventId::Press, UiEventPhase::Start) => Some((button, "down")),
                        (UiEventId::Press, UiEventPhase::End) => Some((button, "up")),
                        _ => None,
                    };
                    services.viewport_input().borrow_mut().forward_game_pointer(
                        &mut services.session().borrow_mut(),
                        [x, y],
                        edge,
                    );
                    return Ok(());
                }
                // An active declared tool sees the event first and may call
                // back into the session, so nothing here holds it borrowed.
                let result = services.world_pointer(WorldPointer {
                    phase: match kind {
                        (UiEventId::Press, UiEventPhase::Start) => WorldPointerPhase::Down,
                        (UiEventId::Press, UiEventPhase::End) => WorldPointerPhase::Up,
                        _ => WorldPointerPhase::Move,
                    },
                    button,
                    modifiers: ToolModifiers {
                        shift: modifiers.contains(UiActionModifiers::SHIFT),
                        control: modifiers.contains(UiActionModifiers::CONTROL),
                        alt: modifiers.contains(UiActionModifiers::ALT),
                        meta: modifiers.contains(UiActionModifiers::META),
                    },
                    position,
                    buffer_position: [x, y],
                });
                if let Some(result) = result {
                    render.refresh_editor(
                        &mut services.session().borrow_mut(),
                        &result.refresh_hints,
                    );
                    crate::actions::result(result)
                } else {
                    Ok(())
                }
            })
            .unwrap_or_else(|| Err("Editor viewport services are unavailable".into())),
    )
}
