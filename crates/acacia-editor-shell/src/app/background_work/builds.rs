use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use acacia_editor::session::{EditorJobId, EditorRefreshHint, EditorSession};
use acacia_editor_host::builds::{BuildFollowUp, BuildService, ScriptBuildStart};
use acacia_editor_host::render_coordinator::RenderCoordinator;
use slint::{ComponentHandle, SharedString};

use super::super::console::push_console_error;
use super::super::floating_windows::FloatingWindows;
use super::super::managed_declarations::sync_editor_declarations;
use super::super::play_actions::presentation::PlayPresentation;
use super::super::play_session::sync_play_session_state;
use super::super::project_capabilities::build_target_for_project;
use super::super::surface_sync::{set_is_building_surfaces, sync_hints_surfaces};
use super::super::toast::{ToastKind, ToastQueue};
use crate::managed_editor::ManagedEditorDeclarations;
use crate::{BuildContract, MainWindow};
use acacia_editor_host::thumbnails::ThumbnailCache;

pub(super) struct BuildTick<'a> {
    pub(super) window: &'a MainWindow,
    pub(super) render: &'a RenderCoordinator,
    pub(super) session: &'a Rc<RefCell<EditorSession>>,
    pub(super) play_presentation: &'a PlayPresentation,
    pub(super) managed_editor: &'a Rc<RefCell<ManagedEditorDeclarations>>,
    pub(super) floating_windows: &'a FloatingWindows,
    pub(super) thumbnails: &'a ThumbnailCache<slint::Image>,
    pub(super) toasts: &'a ToastQueue,
}

pub(super) fn start_script_build(
    service: &mut BuildService,
    window: &MainWindow,
    session: &Rc<RefCell<EditorSession>>,
    floating_windows: &FloatingWindows,
    thumbnails: &ThumbnailCache<slint::Image>,
    defer_play: bool,
) -> ScriptBuildStart {
    let start = service.start_scripts(&mut session.borrow_mut(), defer_play);
    set_is_building_surfaces(window, floating_windows, service.is_building());
    sync_hints(
        window,
        session,
        floating_windows,
        thumbnails,
        &start.result.refresh_hints,
    );
    start
}

pub(super) fn start_native_plugin_build(
    service: &mut BuildService,
    window: &MainWindow,
    session: &Rc<RefCell<EditorSession>>,
    floating_windows: &FloatingWindows,
    thumbnails: &ThumbnailCache<slint::Image>,
    defer_play: bool,
    follow_up_script_build: bool,
) -> ScriptBuildStart {
    let follow_up = match (defer_play, follow_up_script_build) {
        (false, false) => BuildFollowUp::None,
        (true, false) => BuildFollowUp::Play,
        (false, true) => BuildFollowUp::Scripts,
        (true, true) => BuildFollowUp::ScriptsThenPlay,
    };
    let start = service.start_native_plugins(&mut session.borrow_mut(), follow_up);
    set_is_building_surfaces(window, floating_windows, service.is_building());
    sync_hints(
        window,
        session,
        floating_windows,
        thumbnails,
        &start.result.refresh_hints,
    );
    start
}

pub(super) fn start_platform_build(
    service: &mut BuildService,
    window: &MainWindow,
    session: &Rc<RefCell<EditorSession>>,
    floating_windows: &FloatingWindows,
    thumbnails: &ThumbnailCache<slint::Image>,
    project_root: &Path,
    run: bool,
) {
    let build = window.global::<BuildContract>();
    let target = match build_target_for_project(project_root, build.get_build_target_index()) {
        Ok(target) => target,
        Err(error) => {
            build.set_build_window_error(error.into());
            return;
        }
    };
    let profile = if build.get_build_release_mode() {
        "release"
    } else {
        "dev"
    };
    let start = service.start_platform(&mut session.borrow_mut(), target, profile, run);
    build.set_build_window_error(if start.result.is_success() {
        SharedString::new()
    } else {
        start.result.message.clone().into()
    });
    set_is_building_surfaces(window, floating_windows, service.is_building());
    sync_hints(
        window,
        session,
        floating_windows,
        thumbnails,
        &start.result.refresh_hints,
    );
}

pub(super) fn cancel_job(
    service: &mut BuildService,
    window: &MainWindow,
    session: &Rc<RefCell<EditorSession>>,
    floating_windows: &FloatingWindows,
    thumbnails: &ThumbnailCache<slint::Image>,
    job_id: EditorJobId,
) -> bool {
    if !service.cancel_job(&mut session.borrow_mut(), job_id) {
        return false;
    }
    sync_hints(
        window,
        session,
        floating_windows,
        thumbnails,
        &[EditorRefreshHint::Jobs, EditorRefreshHint::Console],
    );
    true
}

pub(super) fn tick(service: &mut BuildService, tick: BuildTick<'_>) {
    let update = service.poll(
        &mut tick.session.borrow_mut(),
        tick.render,
        &mut tick.managed_editor.borrow_mut(),
    );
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
        if let Err(error) = tick
            .play_presentation
            .enter(tick.window, tick.floating_windows)
        {
            push_console_error(
                tick.window,
                tick.session,
                tick.floating_windows,
                error.to_string(),
                "play",
            );
        }
    }
    set_is_building_surfaces(tick.window, tick.floating_windows, service.is_building());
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
