use acacia_editor::{
    project_capabilities::{
        navigation_overlay_capability_for_project, render_authoring_capabilities_for_project,
    },
    state::{BuiltinTool, EditorPanelSnapshot},
};
use acacia_editor_host::{editor_services::EditorServices, session_thread::SessionHandle};
use acacia_ui::script::{UiActionEvent, UiPresentationCommands};
use acacia_ui_api::{UiActionId, UiActionPayloadData, UiDocumentInstanceId};

const VIEWS: [&str; 2] = ["3d", "2d"];

pub(super) fn tool(services: &EditorServices, id: &str) -> Result<(), String> {
    let result = services.activate_tool(id);
    services
        .render()
        .refresh_editor(&mut services.session().borrow_mut(), &result.refresh_hints);
    services.render().request_viewport(1);
    crate::actions::result(result)
}

/// Run a World View tool pill button. The pill shows the view the host
/// reports, so a view it refuses leaves the pill as it was.
pub fn handle(event: &UiActionEvent, session: &SessionHandle) -> Option<Result<(), String>> {
    let Some(UiActionPayloadData::Command(command)) = event.payload() else {
        return None;
    };
    let action = command.action;
    if action == UiActionId::from_name("frame-selected") {
        return crate::authoring::execute("frame-selected", session);
    }
    let named = |prefix: &str, names: &[&str]| {
        names
            .iter()
            .position(|name| action == UiActionId::from_name(&format!("{prefix}{name}")))
            .map(|index| index as i32)
    };
    let picked = if event.authored_id() == "declared-tool" {
        event.item_text_key().map(str::to_owned)
    } else {
        BuiltinTool::ALL
            .into_iter()
            .find(|tool| action == UiActionId::from_name(&format!("viewport-tool-{}", tool.id())))
            .map(|tool| tool.id().to_owned())
    };
    let view_index = named("viewport-view-", &VIEWS);
    let navigation = action == UiActionId::from_name("viewport-navigation");
    if picked.is_none() && view_index.is_none() && !navigation {
        return None;
    }
    Some(
        session
            .with_services(move |services| {
                if let Some(picked) = picked {
                    tool(services, &picked)
                } else if let Some(index) = view_index {
                    services.set_viewport_view_mode(index).map(|_| ())
                } else {
                    let visible = services.render().viewport_view_state().1;
                    services.set_navigation_overlay_visible(!visible);
                    Ok(())
                }
            })
            .unwrap_or_else(|| Err("Editor viewport services are unavailable".into())),
    )
}

/// Publish the tool pill: the active tool, and the view mode and navigation
/// overlay `view` the host last reported.
pub fn publish(
    commands: &mut UiPresentationCommands,
    document: UiDocumentInstanceId,
    snapshot: &EditorPanelSnapshot,
    view: (i32, bool),
) {
    use crate::presentation::{flag, text};
    let active = |on: bool| if on { "active" } else { "" };
    for tool in BuiltinTool::ALL {
        let id = format!("viewport-tool-{}", tool.id());
        let on = snapshot.active_tool.builtin() == Some(tool);
        text(commands, document, &id, active(on));
    }
    for (index, name) in VIEWS.into_iter().enumerate() {
        let id = format!("viewport-view-{name}");
        text(commands, document, &id, active(index as i32 == view.0));
    }
    text(commands, document, "viewport-navigation", active(view.1));
    let root = std::path::Path::new(&snapshot.project_path);
    let view_modes = render_authoring_capabilities_for_project(root).is_ok_and(|(on, ..)| on);
    let navigation = view_modes
        && view.0 == 0
        && navigation_overlay_capability_for_project(root).unwrap_or(false);
    flag(commands, document, "viewport-view-modes", view_modes);
    flag(
        commands,
        document,
        "viewport-navigation-available",
        navigation,
    );
    flag(
        commands,
        document,
        "viewport-editable",
        !snapshot.play_session_state.is_active(),
    );
    flag(
        commands,
        document,
        "viewport-can-frame",
        !snapshot.selected_node_id.is_empty(),
    );
}
