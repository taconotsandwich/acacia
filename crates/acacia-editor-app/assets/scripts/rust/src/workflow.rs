use acacia_core::Resource;
use acacia_editor::state::ConsoleEntry;
use acacia_editor_host::{
    editor_services::EditorServices, game_view_metrics::game_view_surface_metrics,
    play_presentation::RebuildDecision, render_coordinator::tick::EditorSurfaceMetrics,
    session_thread::SessionHandle,
};
use acacia_ui_api::UiActionId;

#[derive(Clone, Default, PartialEq, Eq)]
pub struct EditorWorkflow {
    pub is_building: bool,
}
impl Resource for EditorWorkflow {}

impl EditorWorkflow {
    pub fn dispatch(
        &self,
        action: UiActionId,
        session: &SessionHandle,
        metrics: EditorSurfaceMetrics,
    ) -> Option<Result<(), String>> {
        let name = [
            "play",
            "pause",
            "stop",
            "step",
            "build-scripts",
            "bake-reflections",
        ]
        .into_iter()
        .find(|name| UiActionId::from_name(name) == action)?;
        let source = if name == "bake-reflections" {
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

    fn run(
        name: &str,
        services: &EditorServices,
        metrics: EditorSurfaceMetrics,
    ) -> Result<(), String> {
        let play = services.play_presentation();
        let surface =
            game_view_surface_metrics(metrics.game_view, metrics.world, play.game_view_size());
        match name {
            "play" => play.begin_build_check().map(|_| ()),
            "pause" => play
                .toggle_pause()
                .map(|_| ())
                .map_err(|error| error.to_string()),
            "stop" => play.exit().map(|_| ()).map_err(|error| error.to_string()),
            "step" => play.step(surface, 1).and_then(crate::actions::result),
            "bake-reflections" => services
                .start_lighting_bake(
                    acacia_editor_protocol::routes::LightingBakeAction::Reflections,
                )
                .map(|_| ()),
            "build-scripts" => {
                let result = services
                    .background()
                    .start_script_build(&mut services.session().borrow_mut(), false)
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
) -> Result<(), String> {
    report(session, "play", move |services| {
        let play = services.play_presentation();
        let surface =
            game_view_surface_metrics(metrics.game_view, metrics.world, play.game_view_size());
        play.decide_rebuild(decision, services.background(), surface)
            .map(|_| ())
            .map_err(|error| error.to_string())
    })
}

fn report(
    session: &SessionHandle,
    source: &'static str,
    action: impl FnOnce(&EditorServices) -> Result<(), String> + Send + 'static,
) -> Result<(), String> {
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
        .ok_or_else(|| "The editor services are unavailable.".to_owned())
}
