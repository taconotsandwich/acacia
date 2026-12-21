//! The new project sheet: its template, name, location, git repository and
//! engine packages.

use std::path::Path;

use acacia_launcher::project::slug_from_project_name;
use acacia_ui_mount::dom::UICollectionRow;

use super::View;
use crate::state::LauncherState;

pub(super) fn show(view: &mut View, state: &LauncherState) {
    let controller = &state.controller;
    let problem = name_problem(controller.project_root(), &state.project_name);
    view.text("project-name", state.project_name.clone());
    view.text("package-filter", controller.wizard().filter.clone());
    view.text(
        "create-caption",
        if !state.create_error.is_empty() {
            state.create_error.clone()
        } else if let Some(problem) = &problem {
            problem.clone()
        } else {
            controller.preview_project_path(&state.project_name)
        },
    );
    view.text(
        "caption-tone",
        if !state.create_error.is_empty() || problem.is_some() {
            "warn"
        } else {
            ""
        },
    );
    view.text("name-box", if problem.is_some() { "is-invalid" } else { "" });
    view.flag("can-create", problem.is_none());
    view.flag("create-git", !controller.wizard().skip_git_init);
    let rows = controller.wizard().rows();
    let selected_count = rows.iter().filter(|row| !row.is_header && row.enabled).count();
    view.text("packages-selected", format!("{selected_count} selected"));
    let packages = rows
        .into_iter()
        .map(|row| {
            let key = if row.is_header {
                format!("header:{}", row.name)
            } else {
                row.id.clone()
            };
            UICollectionRow::new(key)
                .text(
                    "class",
                    if row.is_header {
                        "pkg-group"
                    } else if row.requested {
                        "is-requested"
                    } else if row.enabled {
                        "is-enabled"
                    } else if row.state == "Unsupported" {
                        "is-unavailable"
                    } else {
                        ""
                    },
                )
                .text("name", if row.is_header { row.name } else { row.id })
                .text("description", row.description)
                .text("state", row.state)
                .text("action", &row.action)
                .text("tooltip", package_tooltip(&row.action))
                .text("toggle", package_toggle(&row.action))
                .flag("package", !row.is_header)
                .flag("action-visible", !row.action.is_empty())
                .flag("editable", row.editable && !row.action.is_empty())
        })
        .collect();
    view.rows("packages", packages);
    let templates = state
        .templates
        .iter()
        .map(|(id, label)| {
            let (subtitle, is_3d, is_2d, is_empty) = template_presentation(id);
            UICollectionRow::new(id)
                .text("label", label)
                .text("subtitle", subtitle)
                .flag("icon-3d", is_3d)
                .flag("icon-2d", is_2d)
                .flag("icon-empty", is_empty)
                .flag("selected", id == &controller.wizard().template_id)
                .text(
                    "class",
                    if id == &controller.wizard().template_id {
                        "is-selected"
                    } else {
                        ""
                    },
                )
        })
        .collect();
    view.rows("templates", templates);
}

fn template_presentation(id: &str) -> (&'static str, bool, bool, bool) {
    if id.contains("3d") {
        ("3D render, physics", true, false, false)
    } else if id.contains("2d") {
        ("Sprites, 2D physics", false, true, false)
    } else if id.contains("rust") || id.contains("nostd") {
        ("Minimal Rust script", false, false, true)
    } else {
        ("Just core packages", false, false, true)
    }
}

/// Slint draws Add and Remove as icon buttons, and the other package actions
/// as words on a disabled button.
fn package_toggle(action: &str) -> &'static str {
    match action {
        "Add" => "adds",
        "Remove" => "removes",
        _ => "",
    }
}

/// Slint's package cards give only the Add and Remove buttons a tooltip; the
/// static labels say what they mean on their own.
fn package_tooltip(action: &str) -> &'static str {
    match action {
        "Add" => "Add package",
        "Remove" => "Remove package",
        _ => "",
    }
}

/// Why the sheet cannot create a project called `name` under
/// `project_root`, if it cannot: the name is empty, is not a valid project
/// name, or names a folder that is already there.
fn name_problem(project_root: &Path, name: &str) -> Option<String> {
    if name.trim().is_empty() {
        return Some("Enter a project name to continue".into());
    }
    let Ok(slug) = slug_from_project_name(name) else {
        return Some("Use lowercase letters and digits with single hyphens, like 'my-game'".into());
    };
    project_root
        .join(&slug)
        .exists()
        .then(|| format!("A folder named '{slug}' already exists in the projects folder"))
}

#[cfg(test)]
#[path = "../tests/view/new_project.rs"]
mod tests;
