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
    pub rebuild: Option<(String, String)>,
}
impl Resource for EditorWorkflow {}

impl EditorWorkflow {
    pub fn dispatch(
        &mut self,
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
            "rebuild",
            "play-anyway",
            "cancel-rebuild",
        ]
        .into_iter()
        .find(|name| UiActionId::from_name(name) == action)?;
        if matches!(name, "rebuild" | "play-anyway" | "cancel-rebuild") {
            self.rebuild = None;
        }
        Some(
            session
                .with_services(move |services| {
                    let result = Self::run(name, services, metrics);
                    // Slint reports a failed play or build action in the
                    // console, where the Log and the Debugger read it.
                    if let Err(message) = result {
                        let source = if name == "build-scripts" {
                            "build"
                        } else {
                            "play"
                        };
                        services
                            .session()
                            .borrow_mut()
                            .push_console_entry(ConsoleEntry::error(message, source));
                    }
                })
                .ok_or_else(|| "The editor services are unavailable.".to_owned()),
        )
    }

    fn run(
        name: &str,
        services: &EditorServices,
        metrics: EditorSurfaceMetrics,
    ) -> Result<(), String> {
        let play = services.play_presentation();
        let surface = game_view_surface_metrics(
            metrics.game_view,
            metrics.world,
            play.game_view_profile_index(),
        );
        match name {
            "play" => play.begin_build_check().map(|_| ()),
            "pause" => play
                .toggle_pause()
                .map(|_| ())
                .map_err(|error| error.to_string()),
            "stop" => play.exit().map(|_| ()).map_err(|error| error.to_string()),
            "step" => play.step(surface, 1).and_then(crate::actions::result),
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
            decision => play
                .decide_rebuild(
                    match decision {
                        "rebuild" => RebuildDecision::Build,
                        "play-anyway" => RebuildDecision::PlayAnyway,
                        _ => RebuildDecision::Cancel,
                    },
                    services.background(),
                    surface,
                )
                .map(|_| ())
                .map_err(|error| error.to_string()),
        }
    }
}
