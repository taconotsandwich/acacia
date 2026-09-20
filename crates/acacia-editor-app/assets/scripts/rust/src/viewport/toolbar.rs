use acacia_editor::state::EditorPanelSnapshot;
use acacia_editor_host::{
    editor_services::EditorServices, session_thread::SessionHandle,
    viewport_input::active_tool_index,
};
use acacia_ui::script::{UiActionEvent, UiPresentationCommands};
use acacia_ui_api::{
    UiActionId, UiActionKind, UiActionPayloadData, UiDocumentInstanceId, UiValueData,
};

pub(super) fn tool(services: &EditorServices, index: i32) -> Result<(), String> {
    let result = services.activate_transform_tool(index);
    services
        .render()
        .refresh_editor(&mut services.session().borrow_mut(), &result.refresh_hints);
    services.render().request_viewport(1);
    crate::actions::result(result)
}

pub fn handle(event: &UiActionEvent, session: &SessionHandle) -> Option<Result<(), String>> {
    if let Some(UiActionPayloadData::Command(command)) = event.payload() {
        for (index, name) in ["select", "move", "rotate", "scale"]
            .into_iter()
            .enumerate()
        {
            if command.action == UiActionId::from_name(&format!("viewport-tool-{name}")) {
                return Some(
                    session
                        .with_services(move |services| tool(services, index as i32))
                        .unwrap_or_else(|| Err("Editor viewport services are unavailable".into())),
                );
            }
        }
        if command.action == UiActionId::from_name("frame-selected") {
            return crate::authoring::execute("frame-selected", session);
        }
    }
    match (event.authored_id(), event.kind(), event.payload()) {
        (
            "viewport-navigation",
            UiActionKind::ValueChanged,
            Some(UiActionPayloadData::Value(value)),
        ) => {
            let UiValueData::Boolean(value) = value.data().ok()? else {
                return None;
            };
            session.with_services(move |services| {
                services.set_navigation_overlay_visible(value.get());
            })?;
        }
        (
            id @ ("viewport-mode" | "game-profile"),
            UiActionKind::SelectionChanged,
            Some(UiActionPayloadData::Selection(selection)),
        ) => {
            let index = i32::try_from(selection.selected_index.get()?).ok()?;
            let world = id == "viewport-mode";
            return Some(
                session
                    .with_services(move |services| {
                        if world {
                            services.set_viewport_view_mode(index).map(|_| ())
                        } else if services
                            .render()
                            .set_game_view_profile(&mut services.session().borrow_mut(), index)
                        {
                            Ok(())
                        } else {
                            Err("Unknown Game View profile".into())
                        }
                    })
                    .unwrap_or_else(|| Err("Editor viewport services are unavailable".into())),
            );
        }
        _ => return None,
    }
    Some(Ok(()))
}

pub fn publish(
    commands: &mut UiPresentationCommands,
    document: UiDocumentInstanceId,
    snapshot: &EditorPanelSnapshot,
    view: (i32, bool),
) {
    use crate::presentation::{flag, text};
    for (index, name) in ["select", "move", "rotate", "scale"]
        .into_iter()
        .enumerate()
    {
        text(
            commands,
            document,
            &format!("viewport-tool-{name}"),
            if index as i32 == active_tool_index(&snapshot.active_tool) {
                "selected"
            } else {
                ""
            },
        );
    }
    text(commands, document, "viewport-mode", &view.0.to_string());
    flag(commands, document, "viewport-navigation", view.1);
    flag(
        commands,
        document,
        "viewport-editable",
        !snapshot.play_session_state.is_active(),
    );
    text(
        commands,
        document,
        "game-profile",
        &snapshot.presentation.game_view.profile_index.to_string(),
    );
}
