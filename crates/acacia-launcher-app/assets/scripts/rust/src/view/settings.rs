//! The Settings tab: the projects and packages folders, the editor's graphics
//! backend and the engine build the launcher came from.

use std::path::Path;

use acacia_core::GraphicsBackendPreference;
use acacia_launcher::config::graphics_backend_label;
use acacia_launcher::project::expand_user_path;

use super::View;
use crate::state::LauncherState;

pub(super) fn show(view: &mut View, state: &LauncherState) {
    let engine = &state.engine;
    show_folder(
        view,
        &PROJECTS,
        &state.project_root_input,
        state.controller.project_root(),
    );
    show_folder(
        view,
        &PACKAGES,
        &state.package_root_input,
        state.controller.package_root(),
    );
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

/// A folder row of the Settings tab: the bindings of its field, the box
/// around it, the caption under it and its Apply button, and what goes in the
/// folder it names.
struct FolderRow {
    input: &'static str,
    field_box: &'static str,
    caption: &'static str,
    caption_tone: &'static str,
    can_apply: &'static str,
    /// What new things go in the folder, as the captions name them.
    holds: &'static str,
    /// Whether the folder in use may be missing because the first thing made
    /// in it makes it. The project list is read from the projects folder, so
    /// a missing one is a problem its row shows.
    made_by_first: bool,
}

const PROJECTS: FolderRow = FolderRow {
    input: "root-input",
    field_box: "root-box",
    caption: "root-caption",
    caption_tone: "root-caption-tone",
    can_apply: "can-apply-root",
    holds: "projects",
    made_by_first: false,
};

const PACKAGES: FolderRow = FolderRow {
    input: "package-root-input",
    field_box: "package-root-box",
    caption: "package-root-caption",
    caption_tone: "package-root-caption-tone",
    can_apply: "can-apply-package-root",
    holds: "packages",
    made_by_first: true,
};

/// Show `row` with `input` typed in its field and `current` the folder in
/// use.
fn show_folder(view: &mut View, row: &FolderRow, input: &str, current: &Path) {
    view.text(row.input, input);
    let field = root_field(input, current, row);
    view.text(row.caption_tone, if field.usable { "" } else { "warn" });
    view.text(row.field_box, if field.usable { "" } else { "is-invalid" });
    view.flag(row.can_apply, field.usable && field.changed);
    view.text(row.caption, field.caption);
}

/// What a folder field says about the folder typed in it.
#[derive(Debug, PartialEq, Eq)]
struct RootField {
    /// Whether it is a folder new projects or packages can go in.
    usable: bool,
    /// Whether it is another folder than the one in use.
    changed: bool,
    caption: String,
}

/// Check the folder typed as `input` in `row` against the folder in use,
/// `current`.
fn root_field(input: &str, current: &Path, row: &FolderRow) -> RootField {
    let holds = row.holds;
    let unusable = |caption: &str| RootField {
        usable: false,
        changed: true,
        caption: caption.to_owned(),
    };
    if input.trim().is_empty() {
        return unusable(&format!("Enter the folder new {holds} go in"));
    }
    let Ok(path) = expand_user_path(Path::new(input)) else {
        return unusable("No home folder to expand ~ against");
    };
    let in_use = |caption| RootField {
        usable: true,
        changed: false,
        caption,
    };
    if path == current && row.made_by_first && !path.exists() {
        in_use(format!("New {holds} are created here; the first one makes the folder"))
    } else if !path.exists() {
        unusable("No folder at this path")
    } else if !path.is_dir() {
        unusable("This path is a file, not a folder")
    } else if path == current {
        in_use(format!("New {holds} are created here"))
    } else {
        RootField {
            usable: true,
            changed: true,
            caption: format!("Apply to create new {holds} here"),
        }
    }
}

#[cfg(test)]
#[path = "../tests/view/settings.rs"]
mod tests;
