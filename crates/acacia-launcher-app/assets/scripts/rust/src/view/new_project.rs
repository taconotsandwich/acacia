//! The new project form: its name, template and engine packages.

use acacia_ui_script::UiCollectionRow;

use super::View;
use crate::state::LauncherState;

pub(super) fn show(view: &mut View, state: &LauncherState) {
    let controller = &state.controller;
    view.text("project-name", state.project_name.clone());
    view.text("package-filter", controller.wizard().filter.clone());
    view.text(
        "create-caption",
        if !state.create_error.is_empty() {
            state.create_error.clone()
        } else if state.project_name.is_empty() {
            "Enter a project name to continue".into()
        } else {
            controller.preview_project_path(&state.project_name)
        },
    );
    view.text(
        "caption-tone",
        if !state.create_error.is_empty() || state.project_name.is_empty() {
            "warn"
        } else {
            ""
        },
    );
    view.text("name-box", if state.project_name.is_empty() { "invalid" } else { "" });
    view.flag("create-mode", controller.wizard().open);
    view.flag("can-create", !state.project_name.is_empty());
    let packages = controller
        .wizard()
        .rows()
        .into_iter()
        .map(|row| {
            let key = if row.is_header {
                format!("header:{}", row.name)
            } else {
                row.id.clone()
            };
            UiCollectionRow::new(key)
                .text(
                    "class",
                    if row.is_header {
                        "header"
                    } else if row.requested {
                        "requested"
                    } else if row.enabled {
                        "enabled"
                    } else {
                        ""
                    },
                )
                .text(
                    "name",
                    if row.is_header {
                        row.name
                    } else {
                        format!("{}  {}", row.name, row.id)
                    },
                )
                .text("description", row.description)
                .text("state", format!("{} | {}", row.domain, row.state))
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
            UiCollectionRow::new(id).text("label", label).text(
                "class",
                if id == &controller.wizard().template_id {
                    "selected"
                } else {
                    ""
                },
            )
        })
        .collect();
    view.rows("templates", templates);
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
