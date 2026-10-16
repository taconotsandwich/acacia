use crate::state::LauncherState;
use acacia_launcher::presentation::{
    empty_projects_message, movable_to_trash, project_details, removable_from_list,
};
use acacia_launcher::{GraphicsBackend, ProjectInfo};
use acacia_ui::script::{UiCollectionRow, UiCollectionRows, UiPresentationCommands};
use acacia_ui_api::{UiBindingId, UiDocumentInstanceId, UiValue, UiValueData};

pub struct View {
    text: Vec<(&'static str, String)>,
    flags: Vec<(&'static str, bool)>,
    keys: Vec<(&'static str, &'static str)>,
    projects: Vec<UiCollectionRow>,
    packages: Vec<UiCollectionRow>,
    templates: Vec<UiCollectionRow>,
}

impl View {
    pub fn from_state(state: &LauncherState) -> Self {
        let controller = &state.controller;
        let selection = controller.selection();
        let pending = controller.pending_removal();
        let create = controller.wizard().open;
        let text = vec![
            ("status", state.status.clone()),
            ("project-root", controller.project_root().display().to_string()),
            ("root-input", state.project_root_input.clone()),
            ("project-name", state.project_name.clone()),
            ("external-path", state.external_path.clone()),
            ("package-filter", controller.wizard().filter.clone()),
            ("empty-projects", empty_projects_message(controller.project_root())),
            ("detail-title", if create { "New Project".into() } else { selection.map(|project| project.name.clone()).unwrap_or("No project selected".into()) }),
            ("detail-path", if create { controller.project_root().display().to_string() } else { selection.map(|project| project.path.display().to_string()).unwrap_or("Select a project from the list.".into()) }),
            ("detail-status", if create { "Choose engine packages before creating.".into() } else { selection.map(|project| project.status.clone()).unwrap_or("Select a project, create one, or add an existing project.".into()) }),
            ("detail-tone", if create || selection.is_some_and(|project| project.valid) { "".into() } else { "warn".into() }),
            ("detail-body", selection.map(project_details).unwrap_or_else(|| format!("No project selected.\nProject root: {}\nCreate a new project or add an existing project below.", controller.project_root().display()))),
            ("selected-name", selection.map(|project| project.name.clone()).unwrap_or("No selection".into())),
            ("delete-name", pending.map(delete_question).unwrap_or_default()),
            ("create-caption", if !state.create_error.is_empty() { state.create_error.clone() } else if state.project_name.is_empty() { "Enter a project name to continue".into() } else { controller.preview_project_path(&state.project_name) }),
            ("caption-tone", if !state.create_error.is_empty() || state.project_name.is_empty() { "warn".into() } else { "".into() }),
            ("name-box", if state.project_name.is_empty() { "invalid".into() } else { "".into() }),
            ("graphics-native", GraphicsBackend::Native.label().into()),
        ];
        let flags = vec![
            ("create-mode", create),
            ("browse-mode", !create),
            ("has-projects", !controller.projects().is_empty()),
            ("no-projects", controller.projects().is_empty()),
            ("can-create", !state.project_name.is_empty()),
            ("has-selection", selection.is_some()),
            ("show-selection-actions", !create && selection.is_some()),
            ("can-open", selection.is_some_and(|project| project.valid)),
            ("confirm-delete", !create && pending.is_some()),
            (
                "can-remove",
                pending
                    .is_some_and(|project| removable_from_list(project.external, project.missing)),
            ),
            (
                "can-trash",
                pending.is_some_and(|project| movable_to_trash(project.missing)),
            ),
            ("can-browse", !state.folder_open),
        ];
        let keys = vec![("graphics-backend", controller.graphics_backend().name())];
        let projects = controller
            .projects()
            .iter()
            .map(|project| {
                UiCollectionRow::new(project.path.to_string_lossy())
                    .text("name", &project.name)
                    .text("path", project.path.display().to_string())
                    .text(
                        "status",
                        if project.external {
                            "External"
                        } else {
                            &project.status
                        },
                    )
                    .text(
                        "class",
                        if selection.is_some_and(|selected| selected.path == project.path) {
                            "selected"
                        } else {
                            ""
                        },
                    )
                    .text("validity", if project.valid { "" } else { "invalid" })
            })
            .collect();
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
        Self {
            text,
            flags,
            keys,
            projects,
            packages,
            templates,
        }
    }

    pub fn publish(
        self,
        commands: &mut UiPresentationCommands,
        document: UiDocumentInstanceId,
        collections: &mut UiCollectionRows,
    ) {
        for (name, text) in self.text {
            let value = commands.text_value(&text);
            commands.set_binding(document, UiBindingId::from_name(name), value);
        }
        for (name, flag) in self.flags {
            commands.set_binding(
                document,
                UiBindingId::from_name(name),
                UiValue::boolean(flag),
            );
        }
        for (name, key) in self.keys {
            let value = UiValue::new(UiValueData::CollectionKey(commands.text_key(key)));
            commands.set_binding(document, UiBindingId::from_name(name), value);
        }
        collections.publish(commands, document, "projects", self.projects);
        collections.publish(commands, document, "packages", self.packages);
        collections.publish(commands, document, "templates", self.templates);
    }
}

/// Slint's delete banner asks only what it offers.
fn delete_question(project: &ProjectInfo) -> String {
    let name = &project.name;
    match (
        removable_from_list(project.external, project.missing),
        movable_to_trash(project.missing),
    ) {
        (true, true) => format!("Remove {name} from the list, or move it to Trash?"),
        (true, false) => format!("Remove {name} from the list?"),
        _ => format!("Move {name} to Trash?"),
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
