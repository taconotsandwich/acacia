use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::session::{EditorRefreshHint, EditorSession};
use acacia_editor_host::builds::BuildUpdate;

use super::super::console::push_console_error;
use super::super::floating_windows::FloatingWindows;
use super::super::managed_declarations::sync_editor_declarations;
use super::super::play_session::sync_play_session_state;
use super::super::surface_sync::{set_is_building_surfaces, sync_hints_surfaces};
use super::super::toast::{ToastKind, ToastQueue};
use crate::managed_editor::ManagedEditorDeclarations;
use crate::MainWindow;
use acacia_editor_host::play_presentation::PlayPresentation;
use acacia_editor_host::thumbnails::ThumbnailCache;

pub(super) struct BuildSurfaces<'a> {
    pub(super) window: &'a MainWindow,
    pub(super) session: &'a Rc<RefCell<EditorSession>>,
    pub(super) play_presentation: &'a PlayPresentation,
    pub(super) managed_editor: &'a Rc<RefCell<ManagedEditorDeclarations>>,
    pub(super) floating_windows: &'a FloatingWindows,
    pub(super) thumbnails: &'a ThumbnailCache<slint::Image>,
    pub(super) toasts: &'a ToastQueue,
}

pub(super) fn present(update: BuildUpdate, is_building: bool, tick: BuildSurfaces<'_>) {
    sync_play_session_state(
        tick.window,
        tick.floating_windows,
        tick.session.borrow().play_session_state(),
    );
    if let Some(manifest) = update.declarations {
        sync_editor_declarations(
            tick.window,
            &tick.managed_editor.borrow(),
            tick.floating_windows,
            &manifest,
        );
    }
    for warning in update.warnings {
        tick.toasts.push(tick.window, ToastKind::Warn, warning);
    }
    if update.enter_play {
        if let Err(error) = super::super::play_actions::presentation::present(
            tick.window,
            tick.floating_windows,
            tick.play_presentation,
            |play, surface| play.enter(surface),
        ) {
            push_console_error(
                tick.window,
                tick.session,
                tick.floating_windows,
                error.to_string(),
                "play",
            );
        }
    }
    set_is_building_surfaces(tick.window, tick.floating_windows, is_building);
    sync_hints(
        tick.window,
        tick.session,
        tick.floating_windows,
        tick.thumbnails,
        &update.refresh_hints,
    );
}

fn sync_hints(
    window: &MainWindow,
    session: &Rc<RefCell<EditorSession>>,
    floating_windows: &FloatingWindows,
    thumbnails: &ThumbnailCache<slint::Image>,
    hints: &[EditorRefreshHint],
) {
    if !hints.is_empty() {
        sync_hints_surfaces(
            window,
            &session.borrow().snapshot(),
            hints,
            floating_windows,
            thumbnails,
        );
    }
}

#[cfg(test)]
#[path = "../../tests/app/background_work/builds/mod.rs"]
mod tests;
