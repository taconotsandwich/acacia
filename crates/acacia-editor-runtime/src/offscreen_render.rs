//! A frame of a world drawn outside Play, for an agent or a script that asks
//! for a screenshot of the world document at a size of its choosing. No play
//! session exists to draw it, so it draws in an app of its own, built on the
//! player's plugin assembly for the project, and runs frames until the
//! world's assets are in. The frame names the imported assets its world
//! failed to decode, as a Play step does.

use std::path::Path;

use acacia_app::App;
use acacia_editor_play::{PlayError, RenderedFrame};
use acacia_node::NodeFile;
use acacia_runtime::PlayerComposition;
use acacia_script_fields::field_map::load_named_field_map;

use acacia_node::{NodeComponentRegistry, load_node_file_into_world};

use super::presenter::{self, PlayAdapter, PlayPresenter};
use super::{OwnedApp, failed_loads, imported_assets, play_ui, project_config, world_node};

fn with_offscreen_app<T>(app: App, operation: impl FnOnce(&mut App) -> Result<T, PlayError>) -> Result<T, PlayError> {
    let mut app = OwnedApp::new(app);
    let operation = operation(&mut app);
    let finish = app.finish();
    match (operation, finish) {
        (Ok(value), Ok(())) => Ok(value),
        (Err(error), Ok(())) => Err(error),
        (Ok(_), Err(finish_error)) => Err(PlayError::backend(format!(
            "offscreen application finalization failed: {finish_error}"
        ))),
        (Err(error), Err(finish_error)) => Err(PlayError::backend(format!(
            "{error}; offscreen application finalization also failed: {finish_error}"
        ))),
    }
}

pub(super) fn render_frame(
    node_file: &NodeFile,
    project_root: &Path,
    width: u32,
    height: u32,
    output: &Path,
) -> Result<RenderedFrame, PlayError> {
    let presenter = presenter::linked()
        .ok_or_else(|| PlayError::backend("this Play host links no presenter, so it draws no frames"))?;
    let (width, height) = (width.max(1), height.max(1));
    let screen = acacia_runtime::OffscreenScreen {
        width,
        height,
        scale_factor: 1.0,
        focused: true,
    };
    let mut app = App::new();
    let composition =
        presenter::build_player_app(&mut app, presenter, project_root, false, screen, PlayAdapter::Editor)?;
    with_offscreen_app(app, |app| {
        load_world(app, Some(presenter), &composition, node_file, project_root)?;
        let mut frame = presenter.capture(app, width, height, output)?;
        frame.failed_loads = failed_loads::take(&mut app.world);
        Ok(frame)
    })
}

/// Load `node_file` into `app` the way Play loads it, with the project's
/// settings, renderers and imports in. Scripts are dropped: a screenshot
/// shows the world as authored, not its behaviour.
fn load_world(
    app: &mut App,
    presenter: Option<&dyn PlayPresenter>,
    composition: &PlayerComposition,
    node_file: &NodeFile,
    project_root: &Path,
) -> Result<(), PlayError> {
    if app.world.get_resource::<acacia_loader::AssetServer>().is_none() {
        app.add_plugin(acacia_loader::AssetLoaderPlugin);
    }
    project_config::mount_project_imports(app, project_root, presenter)?;
    failed_loads::collect_each_frame(app);
    acacia_app::load_authored_runtime_settings(&mut app.world, project_root)
        .map_err(|report| PlayError::backend(format!("failed to load settings: {}", report.summary())))?;
    composition
        .apply_renderers(app)
        .map_err(|error| PlayError::backend(format!("failed to merge the project's camera renderers: {error}")))?;

    let scripts_dir = acacia_paths::editor_scripts_native_dir(project_root);
    let field_map = if scripts_dir.join("field_map.bin").exists() || scripts_dir.join("behavior_manifest.json").exists()
    {
        Some(load_named_field_map(&scripts_dir).map_err(|err| {
            PlayError::backend(format!(
                "compiled script metadata in {} is invalid: {err}",
                scripts_dir.display()
            ))
        })?)
    } else {
        None
    };
    let (canonical, _logs) = {
        let registry = app
            .world
            .get_resource::<NodeComponentRegistry>()
            .ok_or_else(|| PlayError::backend("node component registry is not registered"))?;
        // Scripts are dropped here, so no script registers former keys.
        world_node::canonicalize_file(
            node_file,
            &registry,
            field_map.as_ref(),
            &acacia_script_fields::ScriptReferenceFieldRegistry::default(),
            false,
            project_root,
            None,
        )?
    };
    load_node_file_into_world(&mut app.world, &canonical)
        .map_err(|err| PlayError::backend(format!("world load failed: {err}")))?;
    play_ui::hydrate_documents(&mut app.world, project_root)?;
    // Fill the world's imported handles from the import store before the
    // stand-ins go in, so a stand-in only replaces what the store cannot
    // serve.
    imported_assets::hydrate_from_project(&mut app.world, project_root).map_err(|error| {
        PlayError::backend(format!(
            "failed to hydrate imported render assets from the import manifest: {error}"
        ))
    })?;
    imported_assets::stand_in(&mut app.world);
    Ok(())
}

#[cfg(test)]
#[path = "tests/offscreen_render/mod.rs"]
mod tests;
