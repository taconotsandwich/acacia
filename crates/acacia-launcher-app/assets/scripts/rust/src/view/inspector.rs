//! The details pane: the selected project's checks, engine, targets and
//! packages, its actions, and the external project field.

use acacia_launcher::presentation::{movable_to_trash, removable_from_list};
use acacia_launcher::project::ProjectInfo;
use acacia_launcher::project::checks::ProjectCheck;
use acacia_ui_script::UiCollectionRow;

use super::View;
use super::projects::display_path;
use crate::state::LauncherState;

pub(super) fn show(view: &mut View, state: &LauncherState) {
    let controller = &state.controller;
    let selection = controller.selection();
    let create = controller.wizard().open;
    view.text("external-path", state.external_path.clone());
    view.text(
        "detail-title",
        if create {
            "New Project".into()
        } else {
            selection.map_or_else(String::new, |project| project.name.clone())
        },
    );
    view.text(
        "detail-path",
        if create {
            display_path(controller.project_root())
        } else {
            selection.map_or_else(String::new, |project| display_path(&project.path))
        },
    );
    view.flag("browse-mode", !create);
    view.flag("show-title", create || selection.is_some());
    let present = selection.filter(|project| !project.missing);
    let busy = selection.is_some_and(|project| state.editor_busy(&project.path));
    let open = selection.is_some_and(|project| controller.editor_open(&project.path).is_some());
    view.flag("has-selection", selection.is_some());
    view.flag("no-selection", selection.is_none());
    view.flag("show-selection-actions", !create && selection.is_some());
    view.flag("folder-present", present.is_some());
    view.flag("folder-missing", selection.is_some() && present.is_none());
    view.flag("can-open", !busy && present.is_some_and(|project| project.valid));
    view.flag("can-reveal", present.is_some());
    view.flag(
        "can-remove",
        !busy && selection.is_some_and(|project| removable_from_list(project.external, project.missing)),
    );
    view.flag(
        "can-trash",
        !busy && selection.is_some_and(|project| movable_to_trash(project.missing)),
    );
    let reason = selection
        .filter(|_| !create)
        .map_or_else(String::new, |project| action_reason(project, Editor { busy, open }));
    view.flag("has-reason", !reason.is_empty());
    view.text("action-reason", reason);
    view.flag("can-browse", !state.folder_open);
    facts(view, selection);
}

/// Where the selected project stands with the editor.
struct Editor {
    /// An editor is opening it or has it open.
    busy: bool,
    /// The editor has it open, past its start.
    open: bool,
}

/// Why some of the selected project's actions are off, the first reason that
/// applies, or nothing when they are all on: a missing folder, a check that
/// stops the editor opening it, or an editor that has it.
fn action_reason(project: &ProjectInfo, editor: Editor) -> String {
    let blocking = project.checks.iter().find(|check| check.blocks_open());
    if project.missing {
        "Folder not found, so it cannot be opened or revealed".into()
    } else if let Some(check) = blocking {
        format!("{}: {}", check.title(), check.detail())
    } else if !project.valid {
        project.status.clone()
    } else if editor.open {
        "Open in editor. Close it there to open it again, remove or trash it".into()
    } else if editor.busy {
        "Close the editor first to remove or trash this project".into()
    } else {
        String::new()
    }
}

/// What the inspector says about the selected project. With none selected
/// every field is empty, so no stale project shows through.
fn facts(view: &mut View, selection: Option<&ProjectInfo>) {
    let checks = selection.map(check_rows).unwrap_or_default();
    view.rows(
        "checks",
        checks
            .into_iter()
            .enumerate()
            .map(|(index, row)| {
                UiCollectionRow::new(format!("check:{index}"))
                    .text("glyph", row.tone.glyph())
                    .text("title", row.title)
                    .text("detail", row.detail)
                    .text("tone", row.tone.name())
            })
            .collect(),
    );
    view.text(
        "detail-engine",
        selection
            .and_then(|project| project.engine_version.clone())
            .unwrap_or("Unknown".into()),
    );
    view.text(
        "detail-targets",
        selection
            .filter(|project| !project.platform_targets.is_empty())
            .map(|project| project.platform_targets.join(", "))
            .unwrap_or("None".into()),
    );
    let packages = selection.map_or(&[][..], |project| &project.engine_packages);
    view.text("packages-title", format!("Packages · {}", packages.len()));
    view.rows("package-chips", selection.map(package_chips).unwrap_or_default());
}

/// How many packages the inspector names before it folds the rest into one
/// chip.
const SHOWN_PACKAGES: usize = 6;

/// A chip for each package `project` ends up with, the ones it asks for
/// first, and past the first few one chip that counts the rest and names
/// them in its tooltip.
fn package_chips(project: &ProjectInfo) -> Vec<UiCollectionRow> {
    let requested = |package: &String| project.requested_engine_packages.contains(package);
    let mut packages: Vec<&String> = project.engine_packages.iter().collect();
    packages.sort_by_key(|package| !requested(package));
    let folded = packages.len() > SHOWN_PACKAGES;
    let shown = if folded { SHOWN_PACKAGES } else { packages.len() };
    let mut chips: Vec<_> = packages[..shown]
        .iter()
        .map(|package| {
            UiCollectionRow::new(package.as_str())
                .text("id", package.as_str())
                .text("class", if requested(package) { "requested" } else { "" })
                .text("rest", "")
        })
        .collect();
    if folded {
        let rest = &packages[shown..];
        chips.push(
            UiCollectionRow::new("more")
                .text("id", format!("+{}", rest.len()))
                .text("class", "more")
                .text(
                    "rest",
                    rest.iter()
                        .map(|package| package.as_str())
                        .collect::<Vec<_>>()
                        .join(", "),
                ),
        );
    }
    chips
}

/// How one check came out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CheckTone {
    Pass,
    /// Failed, but the editor opens the project anyway.
    Warn,
    /// Failed, and the editor cannot open the project.
    Fail,
    /// Not run, because a check it depends on failed.
    Skipped,
}

impl CheckTone {
    fn name(self) -> &'static str {
        match self {
            Self::Pass => "pass",
            Self::Warn => "warn",
            Self::Fail => "fail",
            Self::Skipped => "skipped",
        }
    }

    fn glyph(self) -> &'static str {
        match self {
            Self::Pass => "✓",
            Self::Warn => "⚠",
            Self::Fail => "✕",
            Self::Skipped => "–",
        }
    }
}

/// One line of the inspector's checks: what was checked and how it came out.
#[derive(Clone, Debug, PartialEq, Eq)]
struct CheckRow {
    title: &'static str,
    tone: CheckTone,
    detail: String,
}

/// Every check on `project`, in the order they run, whether it passed or not.
fn check_rows(project: &ProjectInfo) -> Vec<CheckRow> {
    let found = |wanted: fn(&ProjectCheck) -> bool| project.checks.iter().find(|check| wanted(check));
    let failed = |check: &ProjectCheck| CheckRow {
        title: check.title(),
        tone: if check.blocks_open() {
            CheckTone::Fail
        } else {
            CheckTone::Warn
        },
        detail: check.detail(),
    };
    let passed = |title, detail: String| CheckRow {
        title,
        tone: CheckTone::Pass,
        detail,
    };
    let manifest = found(|check| matches!(check, ProjectCheck::ManifestError(_)));
    // Resolving the packages always enables the core package, so none
    // enabled means they did not resolve.
    let resolved = !project.engine_packages.is_empty();
    let skipped = |title| CheckRow {
        title,
        tone: CheckTone::Skipped,
        detail: if project.missing {
            "Not checked while the folder is missing.".into()
        } else if manifest.is_some() {
            "Not checked until acacia.toml loads.".into()
        } else {
            "Not checked until its packages resolve.".into()
        },
    };

    let folder = if project.missing {
        failed(&ProjectCheck::FolderMissing)
    } else {
        passed("Folder", "The project folder is on disk.".into())
    };
    let manifest_row = match manifest {
        _ if project.missing => skipped("Manifest"),
        Some(check) => failed(check),
        None => passed("Manifest", "acacia.toml parses.".into()),
    };
    let packages = match found(|check| matches!(check, ProjectCheck::UnsupportedPackages(_))) {
        Some(check) => failed(check),
        None if project.missing || manifest.is_some() => skipped("Packages"),
        None => passed("Packages", "This build has every enabled package.".into()),
    };
    let engine = match found(|check| matches!(check, ProjectCheck::EngineVersion { .. })) {
        Some(check) => failed(check),
        None if !resolved => skipped("Engine version"),
        None => passed(
            "Engine version",
            format!(
                "Matches this engine, {}.",
                project.engine_version.as_deref().unwrap_or_default()
            ),
        ),
    };
    let platform = match found(|check| matches!(check, ProjectCheck::NoPlatformTarget)) {
        Some(check) => failed(check),
        None if !resolved => skipped("Platform target"),
        None => passed("Platform target", project.platform_targets.join(", ")),
    };
    vec![folder, manifest_row, engine, packages, platform]
}

#[cfg(test)]
#[path = "../tests/view/inspector.rs"]
mod tests;
