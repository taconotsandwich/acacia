use acacia_core::Resource;
use acacia_editor::state::ConsoleEntry;
use acacia_editor_host::{
    builds::BuildRoles, editor_services::EditorServices, game_view_metrics::game_view_surface_metrics,
    play_presentation::RebuildDecision, render_coordinator::tick::EditorSurfaceMetrics, session_thread::SessionHandle,
};
use acacia_ui_api::UIActionId;

#[derive(Clone, Default, PartialEq, Eq)]
pub struct EditorWorkflow {
    pub is_building: bool,
}
impl Resource for EditorWorkflow {}

impl EditorWorkflow {
    pub fn dispatch(
        &self,
        action: UIActionId,
        session: &SessionHandle,
        metrics: EditorSurfaceMetrics,
    ) -> Option<Result<(), crate::actions::ShellActionError>> {
        let name = [
            "play",
            "pause",
            "stop",
            "step",
            "build-scripts",
            "bake-reflections",
            "bake-lighting",
            "create-lighting-profile",
            "use-lighting-profile",
            "default-lighting-profile",
            "show-texel-density",
        ]
        .into_iter()
        .find(|name| UIActionId::from_name(&format!("--{name}")) == action)?;
        let source = if name.starts_with("bake-") || name == "create-lighting-profile" {
            "lighting"
        } else if name == "build-scripts" {
            "build"
        } else {
            "play"
        };
        Some(report(session, source, move |services| {
            Self::run(name, services, metrics)
        }))
    }

    fn run(name: &str, services: &EditorServices, metrics: EditorSurfaceMetrics) -> Result<(), String> {
        let play = services.play_presentation();
        let surface = game_view_surface_metrics(metrics.game_view, metrics.world, play.game_view_size());
        match name {
            "play" => play.begin_build_check().map(|_| ()).map_err(|error| error.to_string()),
            "pause" => play.toggle_pause().map(|_| ()).map_err(|error| error.to_string()),
            "stop" => play.exit().map(|_| ()).map_err(|error| error.to_string()),
            "step" => play
                .step(surface, 1)
                .map_err(|error| error.to_string())
                .and_then(|command| crate::actions::result(command).map_err(|error| error.to_string())),
            "bake-reflections" | "bake-lighting" => {
                use acacia_editor_protocol::routes::LightingBakeAction;
                let action = if name == "bake-reflections" {
                    LightingBakeAction::Reflections
                } else {
                    let profile = services.session().borrow().presentation().lighting_profile.clone();
                    LightingBakeAction::Scene { profile }
                };
                services
                    .start_lighting_bake(action)
                    .map(|_| ())
                    .map_err(|error| error.to_string())
            }
            "show-texel-density" => {
                let mut session = services.session().borrow_mut();
                let show = !session.presentation().show_texel_density;
                session.presentation_mut().show_texel_density = show;
                Ok(())
            }
            "use-lighting-profile" => {
                let mut session = services.session().borrow_mut();
                let snapshot = session.snapshot();
                let path = snapshot
                    .assets
                    .iter()
                    .find(|asset| {
                        asset.id == snapshot.selected_asset_id && asset.kind == "acacia.light3d.lightingbakeprofile"
                    })
                    .map(|asset| asset.path.clone())
                    .ok_or("Select a LightingBakeProfileAsset data asset first.")?;
                session.presentation_mut().lighting_profile = Some(path);
                Ok(())
            }
            "default-lighting-profile" => {
                services.session().borrow_mut().presentation_mut().lighting_profile = None;
                Ok(())
            }
            "create-lighting-profile" => {
                let mut session = services.session().borrow_mut();
                let (result, id) =
                    session.create_data_asset("acacia.light3d.lightingbakeprofile", "LightingBakeProfileAsset");
                if result.is_success() {
                    if let Some(id) = id {
                        session.select_asset(&id);
                    }
                    Ok(())
                } else {
                    Err(result.message)
                }
            }
            "build-scripts" => {
                let mut session = services.session().borrow_mut();
                let roles = BuildRoles::in_use(&session);
                let result = services
                    .background()
                    .start_script_build(&mut session, roles, false)
                    .result;
                if result.is_success() {
                    Ok(())
                } else {
                    Err(result.message)
                }
            }
            _ => unreachable!("dispatch runs only the workflow's actions"),
        }
    }
}

/// Answer the question the build check asked before entering Play.
pub fn decide_rebuild(
    decision: RebuildDecision,
    session: &SessionHandle,
    metrics: EditorSurfaceMetrics,
) -> Result<(), crate::actions::ShellActionError> {
    report(session, "play", move |services| {
        let play = services.play_presentation();
        let surface = game_view_surface_metrics(metrics.game_view, metrics.world, play.game_view_size());
        play.decide_rebuild(decision, services.background(), surface)
            .map(|_| ())
            .map_err(|error| error.to_string())
    })
}

fn report(
    session: &SessionHandle,
    source: &'static str,
    action: impl FnOnce(&EditorServices) -> Result<(), String> + Send + 'static,
) -> Result<(), crate::actions::ShellActionError> {
    session
        .with_services(move |services| {
            // Slint reports a failed play or build action in the console,
            // where the Log and the Debugger read it.
            if let Err(message) = action(services) {
                services
                    .session()
                    .borrow_mut()
                    .push_console_entry(ConsoleEntry::error(message, source));
            }
        })
        .ok_or(crate::actions::ShellActionError::ServicesUnavailable)
}
