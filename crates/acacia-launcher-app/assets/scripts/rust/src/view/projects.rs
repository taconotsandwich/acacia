//! The project list: its filter and sort, and the Running and Recent rows.

use std::path::Path;

use acacia_launcher::presentation::list::{EditorOpen, ProjectRow, ProjectSection};
use acacia_launcher::project::ProjectInfo;
use acacia_ui_script::UiCollectionRow;

use super::View;
use crate::state::LauncherState;

pub(super) fn show(view: &mut View, state: &LauncherState, now_ms: u64) {
    let controller = &state.controller;
    let selection = controller.selection();
    let root = controller.project_root();
    view.text(
        "project-root",
        format!(
            "{}: {}",
            if root.is_dir() {
                "Projects folder"
            } else {
                "Projects folder not found"
            },
            display_path(root)
        ),
    );
    view.text("project-filter", controller.list().filter.clone());
    view.key("project-sort", controller.list().sort.name());
    let rows = controller.project_rows();
    let listed = !controller.projects().is_empty();
    view.flag("has-projects", !rows.is_empty());
    view.flag("no-projects", !listed);
    view.flag("no-matches", listed && rows.is_empty());
    view.text(
        "no-matches-text",
        format!("No projects match '{}'", controller.list().filter),
    );
    let rows = rows
        .into_iter()
        .map(|row| match row {
            ProjectRow::Header { section, count } => header(section, count),
            ProjectRow::Project { project, open } => card(
                project,
                open,
                selection.is_some_and(|selected| selected.path == project.path),
                now_ms,
            ),
        })
        .collect();
    view.rows("projects", rows);
}

/// A section's header row. Every row sets every field the template reads,
/// so a recycled row never keeps another row's text.
fn header(section: ProjectSection, count: usize) -> UiCollectionRow {
    UiCollectionRow::new(format!("header:{}", section.label()))
        .text("title", format!("{} · {count}", section.label()))
        .text("subtitle", "")
        .text("name", "")
        .text("path", "")
        .text("status", "")
        .text("class", "")
        .text("validity", "")
        .text("dot", "")
        .flag("header", true)
        .flag("project", false)
}

fn card(project: &ProjectInfo, open: Option<EditorOpen>, selected: bool, now_ms: u64) -> UiCollectionRow {
    UiCollectionRow::new(project.path.to_string_lossy())
        .text("title", "")
        .text("subtitle", subtitle(project))
        .text("name", &project.name)
        .text("path", project.path.display().to_string())
        .text("status", status(project, open, now_ms))
        .text("class", if selected { "selected" } else { "" })
        .text("validity", validity(project))
        .text("dot", dot(project, open))
        .flag("header", false)
        .flag("project", true)
}

/// The right of a row: that an editor has the project open, or when it was
/// last opened.
fn status(project: &ProjectInfo, open: Option<EditorOpen>, now_ms: u64) -> String {
    if open.is_some() {
        return "Open in editor".into();
    }
    opened_ago(project.last_opened_unix, now_ms / 1000)
}

/// The line under a project's name: that its folder is gone, the check that
/// stops the editor opening it or else the first one it fails, why it cannot
/// be opened, or where it is.
fn subtitle(project: &ProjectInfo) -> String {
    let check = project
        .checks
        .iter()
        .find(|check| check.blocks_open())
        .or(project.checks.first());
    if project.missing {
        "Folder not found".into()
    } else if let Some(check) = check {
        format!("{}: {}", check.title(), check.detail())
    } else if !project.valid {
        project.status.clone()
    } else {
        display_path(&project.path)
    }
}

/// A missing project's row is dimmed, and one the editor cannot open warns.
fn validity(project: &ProjectInfo) -> &'static str {
    if project.missing {
        "missing"
    } else if !project.valid {
        "invalid"
    } else {
        ""
    }
}

/// The status dot: an open editor, a missing folder, a project that fails a
/// check, or an idle one.
fn dot(project: &ProjectInfo, open: Option<EditorOpen>) -> &'static str {
    if open.is_some() {
        "running"
    } else if project.missing {
        "missing"
    } else if !project.valid || !project.checks.is_empty() {
        "warn"
    } else {
        "idle"
    }
}

/// When a project was last opened, `last_opened_unix`, said relative to
/// `now_unix`: "Just now", "3 hours ago", "Yesterday", "2 days ago".
fn opened_ago(last_opened_unix: Option<u64>, now_unix: u64) -> String {
    let Some(opened) = last_opened_unix else {
        return "Never opened".into();
    };
    let ago = |count: u64, unit: &str| {
        let plural = if count == 1 { "" } else { "s" };
        format!("{count} {unit}{plural} ago")
    };
    const MINUTE: u64 = 60;
    const HOUR: u64 = 60 * MINUTE;
    const DAY: u64 = 24 * HOUR;
    match now_unix.saturating_sub(opened) {
        seconds if seconds < MINUTE => "Just now".into(),
        seconds if seconds < HOUR => ago(seconds / MINUTE, "minute"),
        seconds if seconds < DAY => ago(seconds / HOUR, "hour"),
        seconds if seconds < 2 * DAY => "Yesterday".into(),
        seconds if seconds < 30 * DAY => ago(seconds / DAY, "day"),
        seconds if seconds < 365 * DAY => ago(seconds / (30 * DAY), "month"),
        seconds => ago(seconds / (365 * DAY), "year"),
    }
}

/// `path` with the user's home folder written as `~`.
pub(super) fn display_path(path: &Path) -> String {
    tilde_path(path, std::env::home_dir().as_deref())
}

/// `path` with `home`, when it starts with it, written as `~`.
fn tilde_path(path: &Path, home: Option<&Path>) -> String {
    match home.and_then(|home| path.strip_prefix(home).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".into(),
        Some(rest) => Path::new("~").join(rest).display().to_string(),
        None => path.display().to_string(),
    }
}

#[cfg(test)]
#[path = "../tests/view/projects.rs"]
mod tests;
