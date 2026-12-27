use acacia_editor::{
    presentation::game_view::{GameViewScale, GameViewSettings, GameViewTransform},
    state::EditorPanelSnapshot,
};
use acacia_editor_host::{game_view_metrics::ViewportSurfaceMetrics, session_thread::SessionHandle};
use acacia_ui_api::{UIEvent, UIPointerButton, UIPropertyId};
use acacia_ui_mount::dom::Document;

use crate::presentation::{number, text};
use crate::ui_event;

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

fn integer_fit(snapshot: &EditorPanelSnapshot, stage: [f32; 3]) -> f32 {
    GameViewTransform::integer_fit(
        [stage[0] * stage[2], stage[1] * stage[2]],
        render_size(&snapshot.presentation.game_view, snapshot.player_window_size, stage),
    )
}

impl ScaleControl {
    pub fn handle(
        &mut self,
        event: &UIEvent,
        stage: Option<[f32; 3]>,
        session: &SessionHandle,
    ) -> Option<Result<(), crate::actions::ShellActionError>> {
        use crate::actions::ShellActionError;
        match (event.authored_id(), event.event_type()) {
            ("game-scale-fit", "command") => {
                return Some(
                    session
                        .with_session(|session| {
                            session
                                .set_game_view_scale(GameViewScale::Fit)
                                .map_err(ShellActionError::GameView)
                        })
                        .unwrap_or_else(|| Err(ShellActionError::refused("Editor session has stopped"))),
                );
            }
            ("game-scale-integer", "command") => {
                return Some(
                    session
                        .with_session(|session| {
                            let next = match session.snapshot().presentation.game_view.scale {
                                GameViewScale::IntegerFit => GameViewScale::Fit,
                                _ => GameViewScale::IntegerFit,
                            };
                            session.set_game_view_scale(next).map_err(ShellActionError::GameView)
                        })
                        .unwrap_or_else(|| Err(ShellActionError::refused("Editor session has stopped"))),
                );
            }
            ("game-scale", "input") if event.subject() == UIPropertyId::VALUE.value() => {
                let fraction = ui_event::number(event)? as f32;
                let snapshot = session.read().snapshot;
                let minimum = fit(&snapshot, stage?).min(5.0);
                let scale = if fraction <= 0.0 {
                    GameViewScale::Fit
                } else {
                    let raw = minimum + (5.0 - minimum) * fraction;
                    let value = if snapshot.presentation.game_view.scale == GameViewScale::IntegerFit {
                        raw.round().clamp(1.0, 5.0)
                    } else {
                        raw
                    };
                    GameViewScale::Pixels(value)
                };
                return Some(
                    session
                        .with_session(move |session| {
                            session.set_game_view_scale(scale).map_err(ShellActionError::GameView)
                        })
                        .unwrap_or_else(|| Err(ShellActionError::refused("Editor session has stopped"))),
                );
            }
            ("game-input", "pointercancel" | "blur") => {
                self.drag = None;
                return None;
            }
            ("game-input", kind) => {
                let pointer = event.as_pointer()?;
                let stage = stage?;
                let point = [pointer.client_x, pointer.client_y];
                if kind == "pointerdown" && pointer.button == UIPointerButton::Auxiliary {
                    let snapshot = session.read().snapshot;
                    let frame = geometry(&snapshot.presentation.game_view, snapshot.player_window_size, stage);
                    if frame.size[0] <= stage[0] * stage[2] && frame.size[1] <= stage[1] * stage[2] {
                        return None;
                    }
                    self.drag = Some(point);
                } else if kind == "pointerup" && self.drag.is_some() && pointer.button == UIPointerButton::Auxiliary {
                    self.drag = None;
                } else if kind == "pointermove" {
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

    pub fn publish(&self, doc: &Document<'_>, snapshot: &EditorPanelSnapshot, stage: Option<[f32; 3]>) {
        let scale = snapshot.presentation.game_view.scale;
        let minimum = stage.map_or(1.0, |stage| fit(snapshot, stage)).min(5.0);
        let integer_factor = stage.map_or(1.0, |stage| integer_fit(snapshot, stage));
        let fraction = match scale {
            GameViewScale::Fit => 0.0,
            GameViewScale::IntegerFit => {
                if minimum < 5.0 {
                    ((integer_factor - minimum) / (5.0 - minimum)).clamp(0.0, 1.0)
                } else {
                    1.0
                }
            }
            GameViewScale::Pixels(value) => {
                if minimum < 5.0 {
                    ((value - minimum) / (5.0 - minimum)).clamp(0.0, 1.0)
                } else {
                    1.0
                }
            }
        };
        number(doc, "game-scale", f64::from(fraction));
        text(
            doc,
            "game-scale-integer",
            if scale == GameViewScale::IntegerFit {
                "active"
            } else {
                ""
            },
        );
        text(
            doc,
            "game-scale-label",
            &match scale {
                GameViewScale::Fit => "Fit".into(),
                GameViewScale::IntegerFit => format!("{integer_factor:.0}x"),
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
        .ok_or_else(|| crate::actions::ShellActionError::refused("Editor session has stopped"))
}
