use super::*;
use acacia_editor_host::{
    game_view_metrics::panel_point_to_buffer_px,
    viewport_input::{WorldPointer, WorldPointerPhase},
};
use acacia_editor_protocol::viewport::ToolModifiers;
use acacia_ui_api::{UIActionModifiers, UIPointerButton};

pub(super) fn handle(
    view: View,
    event: &UIEvent,
    snapshot: &UIPresentationSnapshot,
    session: &SessionHandle,
) -> Option<Result<(), crate::actions::ShellActionError>> {
    if !matches!(event.event_type(), "pointerdown" | "pointermove" | "pointerup") {
        return None;
    }
    let pointer = event.as_pointer()?;
    let rect = snapshot.element(event.target())?.rect.get()?;
    let kind = event.event_type().to_owned();
    let modifiers = event.modifiers();
    let button = match pointer.button {
        UIPointerButton::Primary => "left",
        UIPointerButton::Secondary => "right",
        UIPointerButton::Auxiliary => "middle",
        UIPointerButton::Back => "back",
        UIPointerButton::Forward => "forward",
        UIPointerButton::None => "",
    };
    let position = [pointer.client_x - rect.x, pointer.client_y - rect.y];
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
                    let edge = match kind.as_str() {
                        "pointerdown" => Some((button, "down")),
                        "pointerup" => Some((button, "up")),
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
                    phase: match kind.as_str() {
                        "pointerdown" => WorldPointerPhase::Down,
                        "pointerup" => WorldPointerPhase::Up,
                        _ => WorldPointerPhase::Move,
                    },
                    button,
                    modifiers: ToolModifiers {
                        shift: modifiers.contains(UIActionModifiers::SHIFT),
                        control: modifiers.contains(UIActionModifiers::CONTROL),
                        alt: modifiers.contains(UIActionModifiers::ALT),
                        meta: modifiers.contains(UIActionModifiers::META),
                    },
                    position,
                    buffer_position: [x, y],
                });
                if let Some(result) = result {
                    render.refresh_editor(&mut services.session().borrow_mut(), &result.refresh_hints);
                    crate::actions::result(result)
                } else {
                    Ok(())
                }
            })
            .unwrap_or(Err(crate::actions::ShellActionError::ViewportServicesUnavailable)),
    )
}
