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
            let Some(root) = context.project_root() else {
                return;
            };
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
            context
                .session()
                .borrow_mut()
                .presentation_mut()
                .assets
                .filter = value.to_string();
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
    assets.on_set_asset_zoom({
        let context = context.clone();
        let weak = window.as_weak();
        move |value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            context
                .session()
                .borrow_mut()
                .presentation_mut()
                .assets
                .set_zoom(value);
            sync_browser_view(&window, &context);
        }
    });
    assets.on_set_asset_list_view({
        let context = context.clone();
        let weak = window.as_weak();
        move |list| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            context
                .session()
                .borrow_mut()
                .presentation_mut()
                .assets
                .set_list(list);
            sync_browser_view(&window, &context);
        }
    });
}

fn sync_browser_view(window: &crate::MainWindow, context: &ActionContext) {
    let view = context.session().borrow().presentation().assets.clone();
    let set = |assets: AssetsContract<'_>| {
        assets.set_assets_list_view(view.is_list());
        assets.set_asset_thumb_zoom(view.zoom());
    };
    set(window.global::<AssetsContract>());
    context
        .ui()
        .floating_windows()
        .for_each(|floating| set(floating.global::<AssetsContract>()));
}
