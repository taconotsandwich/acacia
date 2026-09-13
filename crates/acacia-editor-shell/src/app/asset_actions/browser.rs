use acacia_editor::session::EditorRefreshHint;
use slint::ComponentHandle;

use crate::AssetsContract;

use super::super::action_surface::ActionSurface;
use super::super::command_helpers::run_command;
use super::super::surface_sync::sync_hints_surfaces;
use super::super::ActionContext;
use acacia_editor::project_paths::project_relative_path;

pub(super) fn wire_asset_browser_actions(surface: ActionSurface<'_>, context: &ActionContext) {
    let window = surface.main_window();
    let bridge = surface.global::<crate::EditorActions>();
    let inspector = surface.global::<crate::InspectorContract>();
    let assets = surface.global::<AssetsContract>();

    assets.on_select_asset({
        let context = context.clone();
        let weak = window.as_weak();
        move |id| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let id = id.to_string();
            run_command(&context, &window, move |session| session.select_asset(&id));
        }
    });

    inspector.on_open_reference_asset({
        let context = context.clone();
        let weak = window.as_weak();
        move |id| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let id = id.to_string();
            if id.is_empty() {
                return;
            }
            run_command(&context, &window, move |session| session.select_asset(&id));
        }
    });

    bridge.on_select_project_settings({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&context, &window, move |session| {
                session.select_project_settings()
            });
        }
    });

    assets.on_select_folder({
        let context = context.clone();
        let weak = window.as_weak();
        move |path| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let path = path.to_string();
            run_command(&context, &window, move |session| {
                session.set_asset_browser_folder(&path)
            });
        }
    });

    bridge.on_import_asset({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let root = context.project_root();
            let Some(picked) = rfd::FileDialog::new()
                .set_directory(root.as_path())
                .pick_file()
            else {
                return;
            };
            let arg = project_relative_path(root.as_path(), &picked)
                .unwrap_or_else(|| picked.to_string_lossy().into_owned());
            run_command(&context, &window, move |session| session.import_asset(&arg));
        }
    });

    bridge.on_reimport_asset({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let asset_id = context.session().borrow().snapshot().selected_asset_id;
            if asset_id.is_empty() {
                return;
            }
            run_command(&context, &window, move |session| {
                session.reimport_asset(&asset_id)
            });
        }
    });

    bridge.on_reimport_stale_assets({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&context, &window, |session| session.reimport_stale_assets());
        }
    });

    bridge.on_refresh_assets({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&context, &window, |session| session.refresh_assets());
        }
    });

    assets.on_asset_filter_changed({
        let context = context.clone();
        let weak = window.as_weak();
        move |value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            window.global::<AssetsContract>().set_asset_filter(value);
            let snapshot = context.session().borrow().snapshot();
            sync_hints_surfaces(
                &window,
                &snapshot,
                &[EditorRefreshHint::Assets],
                context.ui().floating_windows(),
                context.ui().thumbnails(),
            );
        }
    });
}
