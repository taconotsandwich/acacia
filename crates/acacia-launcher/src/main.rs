use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use acacia_engine_packages::EditorPackageBuildManifest;
use acacia_launcher::{
    active_session_pid, create_project, create_project_from_template,
    current_editor_package_manifest, default_template_id, delete_project, launch_project,
    package_options_for_selection_with_editor_manifest, packages_for_template, register_project,
    reveal_project, scan_projects_with_editor_manifest, set_project_root, slug_from_project_name,
    template_presets, unregister_project, EditorStartup, LauncherConfig, LauncherStore,
    ProjectInfo, ProjectPackageInfo, SystemTrash,
};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

slint::include_modules!();

mod wheel_scroll;

use wheel_scroll::install_wheel_scroll_hook;

struct LauncherUiState {
    store: LauncherStore,
    config: LauncherConfig,
    editor_manifest: Option<EditorPackageBuildManifest>,
    projects: Vec<ProjectInfo>,
    create_packages: BTreeSet<String>,
    create_package_options: Vec<ProjectPackageInfo>,
    create_filter: String,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::args_os().skip(1).any(|arg| is_help(&arg)) {
        print!(
            "\
Usage:
  acacia-launcher

Open the Acacia project launcher. This is the product's front door: pick or
create a project here to open it in the editor.
"
        );
        return Ok(());
    }

    let store = LauncherStore::discover()?;
    let config = store.load_config()?;
    let editor_manifest = current_editor_package_manifest().unwrap_or(None);
    let state = Rc::new(RefCell::new(LauncherUiState {
        store,
        config,
        editor_manifest,
        projects: Vec::new(),
        create_packages: BTreeSet::new(),
        create_package_options: Vec::new(),
        create_filter: String::new(),
    }));

    let window = AppWindow::new()?;
    install_wheel_scroll_hook(window.window());
    seed_template_presets(&window);
    bind_callbacks(&window, state.clone());
    refresh_window(&window, state.clone(), "Ready");
    window.run()?;
    Ok(())
}

fn is_help(arg: &std::ffi::OsStr) -> bool {
    matches!(arg.to_str(), Some("--help" | "-h"))
}

/// Seed the New Project wizard's template buttons from the bundled editor
/// build profiles' `[template]` metadata (`acacia_launcher::template_presets`).
/// The preset list is static engine data, not launcher state, so it is seeded
/// once at startup rather than each time the wizard opens.
fn seed_template_presets(window: &AppWindow) {
    let rows = template_presets()
        .map(|presets| {
            presets
                .into_iter()
                .map(|(id, label)| TemplatePresetRow {
                    id: id.into(),
                    label: label.into(),
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_else(|err| {
            eprintln!("acacia-launcher: loading bundled template presets failed: {err}");
            Vec::new()
        });
    window.set_template_presets(ModelRc::new(VecModel::from(rows)));
}

mod callbacks;
mod view;

use callbacks::bind_callbacks;
use view::refresh_window;

#[cfg(test)]
#[path = "tests/main/mod.rs"]
mod tests;
