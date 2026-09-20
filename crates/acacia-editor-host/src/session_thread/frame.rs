use std::time::Instant;

use crate::{
    background_work::BackgroundWorkUpdate,
    play_presentation::PlayBuildProgress,
    render_coordinator::tick::{EditorFrameUpdate, EditorSurfaceMetrics},
};

use super::state::SessionState;

pub struct SessionFrame {
    pub viewport_view: (crate::viewport_contract::ViewportViewMode, bool),
    pub declarations: crate::managed_editor::presentation::EditorDeclarationSnapshot,
    pub render: EditorFrameUpdate,
    pub background: BackgroundWorkUpdate,
    pub play_build: Result<PlayBuildProgress, String>,
}

impl SessionState {
    pub(super) fn tick(&mut self, next: EditorSurfaceMetrics) -> Option<SessionFrame> {
        let Self::Live {
            services,
            metrics,
            thumbnails,
        } = self
        else {
            return None;
        };
        metrics.set(next);
        let now = Instant::now();
        let render = services.render().tick_visible(
            &mut services.session().borrow_mut(),
            &services.dock().borrow(),
            &services.viewport_input().borrow(),
            next,
            now,
        );
        let mut background = services.background().tick(
            &mut services.session().borrow_mut(),
            services.render(),
            &mut services.managed_editor().borrow_mut(),
            thumbnails,
            now,
        );
        let surface = crate::game_view_metrics::game_view_surface_metrics(
            next.game_view,
            next.world,
            services.play_presentation().game_view_profile_index(),
        );
        services
            .play_presentation()
            .complete_build_update(&mut background.builds, surface);
        let play_build = services
            .play_presentation()
            .advance_build_check(services.background(), surface)
            .map_err(|error| error.to_string());
        for (error, source) in [
            (render.surfaces.play_error.as_deref(), "play"),
            (render.surfaces.viewport_error.as_deref(), "viewport"),
            (
                render.surfaces.asset_preview_error.as_deref(),
                "asset preview",
            ),
            (play_build.as_ref().err().map(String::as_str), "play"),
        ] {
            if let Some(error) = error {
                services
                    .session()
                    .borrow_mut()
                    .push_console_entry(acacia_editor::state::ConsoleEntry::error(error, source));
            }
        }
        services.session().borrow_mut().publish_snapshot();
        Some(SessionFrame {
            viewport_view: services.render().viewport_view_state(),
            declarations:
                crate::managed_editor::presentation::EditorDeclarationSnapshot::from_services(
                    services,
                ),
            render,
            background,
            play_build,
        })
    }
}
