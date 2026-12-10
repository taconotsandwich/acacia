//! The Settings tab: the projects folder, the editor's graphics backend and
//! the engine build the launcher came from.

use std::path::Path;

use acacia_core::GraphicsBackendPreference;
use acacia_launcher::config::graphics_backend_label;
use acacia_launcher::project::expand_user_path;

use super::View;
use crate::state::LauncherState;

pub(super) fn show(view: &mut View, state: &LauncherState) {
    let engine = &state.engine;
    view.text("root-input", state.project_root_input.clone());
    let root = root_field(&state.project_root_input, state.controller.project_root());
    view.text("root-caption", root.caption);
    view.text("root-caption-tone", if root.usable { "" } else { "warn" });
    view.text("root-box", if root.usable { "" } else { "is-invalid" });
    view.flag("can-apply-root", root.usable && root.changed);
    view.text(
        "graphics-native",
        graphics_backend_label(GraphicsBackendPreference::Native),
    );
    view.key("graphics-backend", state.controller.graphics_backend().name());
    view.text("about-version", engine.version());
    view.text("about-commit", engine.commit());
    view.text("about-tree-class", if engine.is_dirty() { "chip-warn" } else { "" });
    view.text(
        "about-tree",
        if engine.is_dirty() {
            "Built from a tree with uncommitted changes"
        } else {
            "Built from a clean tree"
        },
    );
}

/// What the projects folder field says about the folder typed in it.
#[derive(Debug, PartialEq, Eq)]
struct RootField {
    /// Whether it is a folder new projects can go in.
    usable: bool,
    /// Whether it is another folder than the one in use.
    changed: bool,
    caption: &'static str,
}

/// Check the folder typed as `input` against the folder in use, `current`.
fn root_field(input: &str, current: &Path) -> RootField {
    let unusable = |caption| RootField {
        usable: false,
        changed: true,
        caption,
    };
    if input.trim().is_empty() {
        return unusable("Enter the folder new projects go in");
    }
    let Ok(path) = expand_user_path(Path::new(input)) else {
        return unusable("No home folder to expand ~ against");
    };
    if !path.exists() {
        unusable("No folder at this path")
    } else if !path.is_dir() {
        unusable("This path is a file, not a folder")
    } else if path == current {
        RootField {
            usable: true,
            changed: false,
            caption: "New projects are created here",
        }
    } else {
        RootField {
            usable: true,
            changed: true,
            caption: "Apply to create new projects here",
        }
    }
}

#[cfg(test)]
#[path = "../tests/view/settings.rs"]
mod tests;
