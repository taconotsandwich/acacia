use acacia_editor::{
    project_capabilities::{navigation_overlay_capability_for_project, render_authoring_capabilities_for_project},
    state::{BuiltinTool, EditorPanelSnapshot},
};
use acacia_editor_host::{
    editor_services::EditorServices, render_coordinator::VIEWPORT_SINGLE_FRAME_REQUEST, session_thread::SessionHandle,
};
use acacia_ui_api::{UIActionId, UIEvent};
use acacia_ui_mount::dom::Document;

use crate::ui_event;

const VIEWS: [&str; 2] = ["3d", "2d"];

pub(super) fn tool(services: &EditorServices, id: &str) -> Result<(), crate::actions::ShellActionError> {
    let result = services.activate_tool(id);
    services
        .render()
        .refresh_editor(&mut services.session().borrow_mut(), &result.refresh_hints);
    services.render().request_viewport(1);
    crate::actions::result(result)
}

/// Run a World View tool pill button. The pill shows the view the host
/// reports, so a view it refuses leaves the pill as it was.
pub fn handle(event: &UIEvent, session: &SessionHandle) -> Option<Result<(), crate::actions::ShellActionError>> {
    use crate::actions::ShellActionError;
    let command = event.as_command()?;
    let action = command.command;
    if action == UIActionId::from_name("--frame-selected") {
        return crate::authoring::execute("frame-selected", session);
    }
    let named = |prefix: &str, names: &[&str]| {
        names
            .iter()
            .position(|name| action == UIActionId::from_name(&format!("--{prefix}{name}")))
            .map(|index| index as i32)
    };
    let picked = if event.authored_id() == "declared-tool" {
        ui_event::item_text_key(event).map(str::to_owned)
    } else {
        BuiltinTool::ALL
            .into_iter()
            .find(|tool| action == UIActionId::from_name(&format!("--viewport-tool-{}", tool.id())))
            .map(|tool| tool.id().to_owned())
    };
    let view_index = named("viewport-view-", &VIEWS);
    let pixel_snap = action == UIActionId::from_name("--viewport-pixel-snap");
    let navigation = action == UIActionId::from_name("--viewport-navigation");
    let camera_effects = action == UIActionId::from_name("--viewport-camera-effects");
    if picked.is_none() && view_index.is_none() && !pixel_snap && !navigation && !camera_effects {
        return None;
    }
    Some(
        session
            .with_services(move |services| {
                if let Some(picked) = picked {
                    tool(services, &picked)
                } else if let Some(index) = view_index {
                    services
                        .set_viewport_view_mode(index)
                        .map(|_| ())
                        .map_err(ShellActionError::ViewportViewMode)
                } else if pixel_snap {
                    let snapshot = {
                        let mut editor = services.session().borrow_mut();
                        let next = !editor.snapshot().presentation.pixel_snap_2d;
                        editor.set_pixel_snap_2d(next);
                        editor.snapshot()
                    };
                    services.render().with_viewport(|view| view.sync_snapshot(&snapshot));
                    services.render().request_viewport(VIEWPORT_SINGLE_FRAME_REQUEST);
                    Ok(())
                } else if navigation {
                    let visible = services.render().viewport_view_state().1;
                    services.set_navigation_overlay_visible(!visible);
                    Ok(())
                } else {
                    let follows = services.render().follows_game_camera_effects();
                    services.set_follow_game_camera_effects(!follows);
                    Ok(())
                }
            })
            .unwrap_or(Err(ShellActionError::ViewportServicesUnavailable)),
    )
}

/// Publish the tool pill: the active tool, and the view mode and navigation
/// overlay `view` the host last reported.
pub fn publish(
    doc: &Document<'_>,
    snapshot: &EditorPanelSnapshot,
    view: (i32, bool),
    follows_game_camera_effects: bool,
) {
    use crate::presentation::{flag, text};
    let active = |on: bool| if on { "active" } else { "" };
    for tool in BuiltinTool::ALL {
        let id = format!("viewport-tool-{}", tool.id());
        let on = snapshot.active_tool.builtin() == Some(tool);
        text(doc, &id, active(on));
    }
    for (index, name) in VIEWS.into_iter().enumerate() {
        let id = format!("viewport-view-{name}");
        text(doc, &id, active(index as i32 == view.0));
    }
    text(doc, "viewport-pixel-snap", active(snapshot.presentation.pixel_snap_2d));
    text(doc, "viewport-navigation", active(view.1));
    text(doc, "viewport-camera-effects", active(follows_game_camera_effects));
    let root = std::path::Path::new(&snapshot.project_path);
    let capabilities = render_authoring_capabilities_for_project(root).unwrap_or_default();
    let view_modes = capabilities.0;
    flag(doc, "viewport-pixel-snap-available", view_modes && view.0 == 1);
    flag(
        doc,
        "viewport-camera-effects-available",
        view_modes && capabilities.2 && view.0 == 0,
    );
    let navigation = view_modes && view.0 == 0 && navigation_overlay_capability_for_project(root).unwrap_or(false);
    flag(doc, "viewport-view-modes", view_modes);
    flag(doc, "viewport-navigation-available", navigation);
    flag(doc, "viewport-editable", !snapshot.play_session_state.is_active());
    flag(doc, "viewport-can-frame", !snapshot.selected_node_id.is_empty());
}
