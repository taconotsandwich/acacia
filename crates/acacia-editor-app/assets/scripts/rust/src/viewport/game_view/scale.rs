use acacia_editor::{
    presentation::game_view::{GameViewScale, GameViewSettings, GameViewTransform},
    state::EditorPanelSnapshot,
};
use acacia_editor_host::{game_view_metrics::ViewportSurfaceMetrics, session_thread::SessionHandle};
use acacia_ui_api::{
    UiActionPayloadData, UiBindingId, UiDocumentInstanceId, UiEventId, UiEventPhase, UiPointerButton, UiPropertyId,
    UiValue, UiValueData,
};
use acacia_ui_script::{UiActionEvent, UiPresentationCommands};

use crate::presentation::text;

#[derive(Clone, Default)]
pub(super) struct ScaleControl {
    drag: Option<[f32; 2]>,
}

fn render_size(view: &GameViewSettings, player: (u32, u32), [width, height, display]: [f32; 3]) -> (u32, u32) {
    let surface = ViewportSurfaceMetrics::from_logical(width, height, display).map_or((1, 1), |surface| surface.size());
    view.size(player)
        .unwrap_or(acacia_editor::presentation::GameViewSize::Free)
        .resolve(surface, display)
}

pub(super) fn geometry(
    view: &GameViewSettings,
    player: (u32, u32),
    [width, height, display]: [f32; 3],
) -> GameViewTransform {
    let buffer = render_size(view, player, [width, height, display]);
    GameViewTransform::new([width * display, height * display], buffer, view.scale, view.pan)
}

fn fit(snapshot: &EditorPanelSnapshot, stage: [f32; 3]) -> f32 {
    GameViewTransform::fit(
        [stage[0] * stage[2], stage[1] * stage[2]],
        render_size(&snapshot.presentation.game_view, snapshot.player_window_size, stage),
    )
}

impl ScaleControl {
    pub fn handle(
        &mut self,
        event: &UiActionEvent,
        stage: Option<[f32; 3]>,
        session: &SessionHandle,
    ) -> Option<Result<(), crate::actions::ShellActionError>> {
        use crate::actions::ShellActionError;
        match (event.authored_id(), event.what(), event.payload()) {
            ("game-scale-fit", (UiEventId::Command, UiEventPhase::End), _) => {
                return Some(
                    session
                        .with_session(|session| {
                            session
                                .set_game_view_scale(GameViewScale::Fit)
                                .map_err(ShellActionError::source)
                        })
                        .unwrap_or_else(|| Err(ShellActionError::message("Editor session has stopped"))),
                );
            }
            ("game-scale", (UiEventId::Input, UiEventPhase::End), Some(UiActionPayloadData::Value(value)))
                if event.subject() == UiPropertyId::VALUE.get() =>
            {
                let Ok(UiValueData::Number(value)) = value.data() else {
                    return None;
                };
                let fraction = value as f32;
                let minimum = fit(&session.read().snapshot, stage?).min(5.0);
                let scale = if fraction <= 0.0 {
                    GameViewScale::Fit
                } else {
                    GameViewScale::Pixels(minimum + (5.0 - minimum) * fraction)
                };
                return Some(
                    session
                        .with_session(move |session| {
                            session
                                .set_game_view_scale(scale)
                                .map_err(ShellActionError::source)
                        })
                        .unwrap_or_else(|| Err(ShellActionError::message("Editor session has stopped"))),
                );
            }
            (
                "game-input",
                (UiEventId::Press, UiEventPhase::Cancel)
                | (UiEventId::Focus, UiEventPhase::End)
                | (UiEventId::Mount, UiEventPhase::End),
                _,
            ) => {
                self.drag = None;
                return None;
            }
            ("game-input", kind, Some(UiActionPayloadData::Pointer(pointer))) => {
                let stage = stage?;
                let point = [pointer.window_x, pointer.window_y];
                if kind == (UiEventId::Press, UiEventPhase::Start) && pointer.button == UiPointerButton::Auxiliary {
                    let snapshot = session.read().snapshot;
                    let frame = geometry(&snapshot.presentation.game_view, snapshot.player_window_size, stage);
                    if frame.size[0] <= stage[0] * stage[2] && frame.size[1] <= stage[1] * stage[2] {
                        return None;
                    }
                    self.drag = Some(point);
                } else if kind == (UiEventId::Press, UiEventPhase::End)
                    && self.drag.is_some()
                    && pointer.button == UiPointerButton::Auxiliary
                {
                    self.drag = None;
                } else if kind == (UiEventId::Hover, UiEventPhase::Update) {
                    let previous = self.drag?;
                    self.drag = Some(point);
                    return Some(pan(
                        session,
                        stage,
                        [(point[0] - previous[0]) * stage[2], (point[1] - previous[1]) * stage[2]],
                    ));
                } else {
                    return None;
                }
                return Some(Ok(()));
            }
            _ => {}
        }
        None
    }

    pub fn publish(
        &self,
        commands: &mut UiPresentationCommands,
        document: UiDocumentInstanceId,
        snapshot: &EditorPanelSnapshot,
        stage: Option<[f32; 3]>,
    ) {
        let scale = snapshot.presentation.game_view.scale;
        let minimum = stage.map_or(1.0, |stage| fit(snapshot, stage)).min(5.0);
        let fraction = match scale {
            GameViewScale::Fit => 0.0,
            GameViewScale::Pixels(value) => {
                if minimum < 5.0 {
                    ((value - minimum) / (5.0 - minimum)).clamp(0.0, 1.0)
                } else {
                    1.0
                }
            }
        };
        commands.set_binding(
            document,
            UiBindingId::from_name("game-scale"),
            UiValue::number(f64::from(fraction)),
        );
        text(
            commands,
            document,
            "game-scale-label",
            &match scale {
                GameViewScale::Fit => "Fit".into(),
                GameViewScale::Pixels(value) => format!("{value:.2}x"),
            },
        );
    }
}

pub(super) fn pan(
    session: &SessionHandle,
    stage: [f32; 3],
    delta: [f32; 2],
) -> Result<(), crate::actions::ShellActionError> {
    let player = session.read().snapshot.player_window_size;
    session
        .with_session(move |session| {
            let view = &mut session.presentation_mut().game_view;
            view.pan = [view.pan[0] + delta[0], view.pan[1] + delta[1]];
            view.pan = geometry(view, player, stage).pan;
        })
        .ok_or_else(|| crate::actions::ShellActionError::message("Editor session has stopped"))
}
