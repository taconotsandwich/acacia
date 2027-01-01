use acacia_core::Entity;
use acacia_editor_host::notifications::{EditorNotification, NotificationKind};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui_api::{UIActionId, UIEvent, UIPropertyId};
use acacia_ui_mount::dom::{Document, UICollectionRow, UICollectionRows};

use crate::{
    platform::{EditorPlatform, PlatformRequest, RenameProjectDraft},
    presentation, ui_event,
};

#[derive(Clone, Default)]
pub struct Projects {
    previous: Option<(acacia_editor_host::new_project::NewProjectDraft, Option<u64>, bool)>,
    rename_previous: Option<(RenameProjectDraft, Option<u64>, bool)>,
    templates: Vec<acacia_editor_host::new_project::NewProjectTemplate>,
    dialog: Option<Entity>,
    rename_dialog: Option<Entity>,
}

impl Projects {
    pub fn reset_dialog(&mut self) {
        self.dialog = None;
        self.rename_dialog = None;
    }
    pub fn observe(&mut self, platform: &EditorPlatform) -> bool {
        let next = (
            platform.new_project.clone(),
            platform.project_window,
            platform.dialog_open,
        );
        let rename_next = (
            platform.rename_project.clone(),
            platform.project_window,
            platform.dialog_open,
        );
        let mut changed = false;
        if self.previous.as_ref() != Some(&next) {
            self.previous = Some(next);
            self.templates = platform.templates.clone();
            changed = true;
        }
        if self.rename_previous.as_ref() != Some(&rename_next) {
            self.rename_previous = Some(rename_next);
            changed = true;
        }
        changed
    }

    pub fn command(action: UIActionId, window: u64, platform: &mut EditorPlatform, session: &SessionHandle) -> bool {
        let is = |name: &str| action == UIActionId::from_name(&format!("--{name}"));
        if is("new-project") && !platform.modal_open() {
            let snapshot = session.read();
            let path = &snapshot.snapshot.project_path;
            platform.new_project.begin(
                (!path.is_empty()).then(|| std::path::Path::new(&path)),
                std::env::current_dir().unwrap_or_default(),
            );
            platform.project_window = Some(window);
            return true;
        }
        if is("rename-project") && !platform.modal_open() {
            let snapshot = session.read();
            if snapshot.snapshot.project_path.is_empty() || snapshot.snapshot.play_session_state.is_active() {
                return true;
            }
            let (name, save_name) = session
                .with_session(|session| (session.project_name().to_owned(), session.project_save_name()))
                .unwrap_or_else(|| {
                    (
                        snapshot.snapshot.project_name.clone(),
                        snapshot.snapshot.project_name.clone(),
                    )
                });
            platform.rename_project.begin(name, save_name);
            platform.project_window = Some(window);
            return true;
        }
        if platform.project_window == Some(window) && platform.rename_project.open && !platform.dialog_open {
            if is("rename-project-cancel") {
                platform.rename_project.cancel();
                platform.project_window = None;
                return true;
            }
            if is("rename-project-confirm") {
                let trimmed = platform.rename_project.name.trim().to_owned();
                if trimmed.is_empty() {
                    platform.rename_project.error = "Enter a project name.".into();
                    return true;
                }
                match session.with_session(move |session| session.rename_open_project(&trimmed)) {
                    Some(Ok(result)) => {
                        platform.rename_project.cancel();
                        platform.project_window = None;
                        platform.notifications.push(EditorNotification {
                            kind: NotificationKind::Info,
                            message: format!(
                                "Renamed '{}' to '{}' (save data uses '{}').",
                                result.old_name, result.new_name, result.save_name
                            ),
                        });
                    }
                    Some(Err(error)) => {
                        platform.rename_project.error = error.to_string();
                    }
                    None => {
                        platform.rename_project.error = "The editor session is unavailable.".into();
                    }
                }
                return true;
            }
        }
        if platform.project_window != Some(window) || !platform.new_project.open || platform.dialog_open {
            return false;
        }
        if is("new-project-cancel") {
            platform.new_project.cancel();
            platform.project_window = None;
        } else if is("new-project-confirm") {
            platform
                .requests
                .push(PlatformRequest::CreateProject(platform.new_project.clone()));
            platform.dialog_open = true;
        } else if is("new-project-browse") {
            platform.requests.push(PlatformRequest::BrowseProjectLocation);
            platform.dialog_open = true;
        } else {
            return false;
        }
        true
    }

    pub fn handle(&mut self, event: &UIEvent, platform: &mut EditorPlatform) -> bool {
        if platform.project_window != Some(event.window().value()) || platform.dialog_open {
            return false;
        }
        if platform.rename_project.open {
            if event.authored_id() == "rename-project-dialog" && ui_event::is_popup_close(event) {
                self.rename_dialog = None;
                platform.rename_project.cancel();
                platform.project_window = None;
                return true;
            }
            if event.event_type() == "input"
                && event.subject() == UIPropertyId::TEXT.value()
                && event.authored_id() == "rename-project-name"
            {
                if let Some(text) = ui_event::text(event) {
                    platform.rename_project.edit(text);
                }
                return true;
            }
            return false;
        }
        if !platform.new_project.open {
            return false;
        }
        if event.authored_id() == "new-project-dialog" && ui_event::is_popup_close(event) {
            self.dialog = None;
            platform.new_project.cancel();
            platform.project_window = None;
            return true;
        }
        if event.event_type() == "input" && event.subject() == UIPropertyId::TEXT.value() {
            let Some(field) = event.authored_id().strip_prefix("new-project-") else {
                return false;
            };
            if !matches!(field, "name" | "location") {
                return false;
            }
            if let Some(text) = ui_event::text(event) {
                platform.new_project.edit(field, text);
            }
            return true;
        }
        if event.changed() == Some(UIPropertyId::VALUE) && event.authored_id() == "project-template-radio" {
            if let Some(template) = ui_event::item_text_key(event) {
                platform.new_project.edit("template", template);
            }
            return true;
        }
        false
    }

    pub fn publish(&mut self, doc: &Document<'_>, window: u64, rows: &mut UICollectionRows) {
        if let Some((draft, owner, busy)) = &self.previous {
            let open = draft.open && *owner == Some(window);
            if open {
                if let Some(dialog) = doc.get_element_by_id("new-project-dialog")
                    && self.dialog != Some(dialog.entity())
                {
                    let _ = dialog.show_modal();
                    self.dialog = Some(dialog.entity());
                }
            } else if let Some(dialog_entity) = self.dialog.take()
                && let Some(dialog) = doc.get_element(dialog_entity)
            {
                let _ = dialog.close();
            }
            presentation::flag(doc, "new-project-editable", !busy);
            presentation::flag(doc, "new-project-has-error", !draft.error.is_empty());
            for (name, value) in [
                ("name", &draft.name),
                ("location", &draft.location),
                ("error", &draft.error),
            ] {
                presentation::text(doc, &format!("new-project-{name}"), value);
            }
            presentation::text(doc, "new-project-target", &draft.target_path());
            rows.publish(
                doc,
                "project-templates",
                self.templates
                    .iter()
                    .map(|template| {
                        UICollectionRow::new(&template.id)
                            .text("label", &template.label)
                            .text("description", &template.description)
                            .text("icon", &template.icon)
                            .flag("selected", template.id == draft.template)
                            .text("class", if template.id == draft.template { "selected" } else { "" })
                    })
                    .collect(),
            );
        }
        if let Some((draft, owner, busy)) = &self.rename_previous {
            let open = draft.open && *owner == Some(window);
            if open {
                if let Some(dialog) = doc.get_element_by_id("rename-project-dialog")
                    && self.rename_dialog != Some(dialog.entity())
                {
                    let _ = dialog.show_modal();
                    self.rename_dialog = Some(dialog.entity());
                }
            } else if let Some(dialog_entity) = self.rename_dialog.take()
                && let Some(dialog) = doc.get_element(dialog_entity)
            {
                let _ = dialog.close();
            }
            presentation::flag(doc, "rename-project-editable", !busy);
            presentation::flag(doc, "rename-project-has-error", !draft.error.is_empty());
            presentation::text(doc, "rename-project-name", &draft.name);
            presentation::text(
                doc,
                "rename-project-save-note",
                if draft.save_name.is_empty() {
                    String::new()
                } else {
                    format!(
                        "Save data stays under '{}'. The project folder is not renamed.",
                        draft.save_name
                    )
                }
                .as_str(),
            );
            presentation::text(doc, "rename-project-error", &draft.error);
        }
    }
}
