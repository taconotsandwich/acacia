use acacia_core::Resource;
use acacia_editor_host::{
    game_view_metrics::game_view_surface_metrics, play_presentation::RebuildDecision,
    render_coordinator::tick::EditorSurfaceMetrics, session_thread::SessionHandle,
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
                })
                .unwrap_or_else(|| Err("The editor services are unavailable.".to_owned())),
        )
    }
}
