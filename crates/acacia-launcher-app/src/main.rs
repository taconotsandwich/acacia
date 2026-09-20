use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use acacia_launcher_app::presentation::LauncherController;
use acacia_launcher_app::{current_editor_package_manifest, template_presets, LauncherStore};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

slint::include_modules!();

mod wheel_scroll;

use wheel_scroll::install_wheel_scroll_hook;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::args_os().skip(1).any(|arg| is_help(&arg)) {
        print!(
            "\
Usage:
  acacia-launcher-app

Open the Acacia project launcher. This is the product's front door: pick or
create a project here to open it in the editor.
"
        );
        return Ok(());
    }

    let store = LauncherStore::discover()?;
    let config = store.load_config()?;
    let editor_manifest = current_editor_package_manifest().unwrap_or(None);
    let state = Rc::new(RefCell::new(LauncherController::new(
        store,
        config,
        editor_manifest,
    )));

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
/// build profiles' `[template]` metadata (`acacia_launcher_app::template_presets`).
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
            eprintln!("acacia-launcher-app: loading bundled template presets failed: {err}");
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
