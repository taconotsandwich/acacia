use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

use super::project_capabilities::build_target_for_project;
use super::surface_sync::{set_is_building_surfaces, sync_hints_surfaces};
use super::ui_resources::UiResources;
use super::ActionContext;
use crate::managed_editor::ManagedEditorDeclarations;
use crate::{BuildContract, MainWindow};
use acacia_editor::session::{EditorRefreshHint, EditorSession};
use acacia_editor_host::background_work::BackgroundWorkCoordinator;
use acacia_editor_host::builds::{BuildFollowUp, ScriptBuildStart};
use acacia_editor_host::play_presentation::PlayPresentation;
use acacia_editor_host::render_coordinator::RenderCoordinator;
use slint::ComponentHandle;

mod builds;
use builds::BuildSurfaces;

pub(super) struct BackgroundWorkTick<'a> {
    pub(super) window: &'a MainWindow,
    pub(super) session: &'a Rc<RefCell<EditorSession>>,
    pub(super) render: &'a RenderCoordinator,
    pub(super) play_presentation: &'a PlayPresentation,
    pub(super) managed_editor: &'a Rc<RefCell<ManagedEditorDeclarations>>,
    pub(super) ui: &'a UiResources,
}

pub(super) fn start_script_build(
    window: &MainWindow,
    context: &ActionContext,
    defer_play: bool,
) -> ScriptBuildStart {
    let start = context
        .background()
        .start_script_build(&mut context.session().borrow_mut(), defer_play);
    sync_build_start(window, context, &start);
    start
}

pub(super) fn start_native_plugin_build(
    window: &MainWindow,
    context: &ActionContext,
    follow_up: BuildFollowUp,
) -> ScriptBuildStart {
    let start = context
        .background()
        .start_native_plugin_build(&mut context.session().borrow_mut(), follow_up);
    sync_build_start(window, context, &start);
    start
}

pub(super) fn start_platform_build(window: &MainWindow, context: &ActionContext, run: bool) {
    let build = window.global::<BuildContract>();
    let target = match build_target_for_project(
        context.project_root().as_path(),
        build.get_build_target_index(),
    ) {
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
    let start = context.background().start_platform_build(
        &mut context.session().borrow_mut(),
        target,
        profile,
        run,
    );
    build.set_build_window_error(if start.result.is_success() {
        "".into()
    } else {
        start.result.message.clone().into()
    });
    sync_build_start(window, context, &start);
}

fn sync_build_start(window: &MainWindow, context: &ActionContext, start: &ScriptBuildStart) {
    set_is_building_surfaces(
        window,
        context.ui().floating_windows(),
        context.background().is_building(),
    );
    sync_hints(
        window,
        context.session(),
        context.ui(),
        &start.result.refresh_hints,
    );
}

pub(super) fn sync_hints(
    window: &MainWindow,
    session: &Rc<RefCell<EditorSession>>,
    ui: &UiResources,
    hints: &[EditorRefreshHint],
) {
    if !hints.is_empty() {
        sync_hints_surfaces(
            window,
            &session.borrow().snapshot(),
            hints,
            ui.floating_windows(),
            ui.thumbnails(),
        );
    }
}

pub(super) fn tick(background: &BackgroundWorkCoordinator, tick: BackgroundWorkTick<'_>) {
    let update = background.tick(
        &mut tick.session.borrow_mut(),
        tick.render,
        &mut tick.managed_editor.borrow_mut(),
        tick.ui.thumbnails(),
        Instant::now(),
    );
    builds::present(
        update.builds,
        update.is_building,
        BuildSurfaces {
            window: tick.window,
            session: tick.session,
            play_presentation: tick.play_presentation,
            managed_editor: tick.managed_editor,
            floating_windows: tick.ui.floating_windows(),
            thumbnails: tick.ui.thumbnails(),
            toasts: tick.ui.toasts(),
        },
    );
    sync_hints(tick.window, tick.session, tick.ui, &update.refresh_hints);
}
