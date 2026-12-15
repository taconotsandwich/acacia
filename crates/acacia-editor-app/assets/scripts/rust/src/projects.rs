use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui_api::{
    UiActionId, UiActionPayloadData, UiDocumentInstanceId, UiElementId, UiEventId, UiEventPhase, UiPropertyId,
};
use acacia_ui_script::{UICollectionRow, UICollectionRows, UiActionEvent, UiPresentationCommands};

use crate::{
    elements::Elements,
    platform::{EditorPlatform, PlatformRequest},
    presentation,
};

#[derive(Clone, Default)]
pub struct Projects {
    previous: Option<(acacia_editor_host::new_project::NewProjectDraft, Option<u64>, bool)>,
    templates: Vec<acacia_editor_host::new_project::NewProjectTemplate>,
    dialog: Option<UiElementId>,
}

impl Projects {
    pub fn reset_dialog(&mut self) {
        self.dialog = None;
    }
    pub fn observe(&mut self, platform: &EditorPlatform) -> bool {
        let next = (
            platform.new_project.clone(),
            platform.project_window,
            platform.dialog_open,
        );
        if self.previous.as_ref() == Some(&next) {
            return false;
        }
        self.previous = Some(next);
        self.templates = platform.templates.clone();
        true
    }

    pub fn command(action: UiActionId, window: u64, platform: &mut EditorPlatform, session: &SessionHandle) -> bool {
        let is = |name: &str| action == UiActionId::from_name(&format!("--{name}"));
        if is("new-project") && !platform.dialog_open {
            let snapshot = session.read();
            let path = &snapshot.snapshot.project_path;
            platform.new_project.begin(
                (!path.is_empty()).then(|| std::path::Path::new(&path)),
                std::env::current_dir().unwrap_or_default(),
            );
            platform.project_window = Some(window);
            return true;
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

    pub fn handle(&mut self, event: &UiActionEvent, platform: &mut EditorPlatform) -> bool {
        if platform.project_window != Some(event.window()) || !platform.new_project.open || platform.dialog_open {
            return false;
        }
        if event.authored_id() == "new-project-dialog" && event.what() == (UiEventId::Popup, UiEventPhase::End) {
            self.dialog = None;
            platform.new_project.cancel();
            platform.project_window = None;
            return true;
        }
        match event.payload() {
            Some(UiActionPayloadData::Value(_))
                if event.what() == (UiEventId::Input, UiEventPhase::End)
                    && event.subject() == UiPropertyId::TEXT.value() =>
            {
                let Some(field) = event.authored_id().strip_prefix("new-project-") else {
                    return false;
                };
                if !matches!(field, "name" | "location") {
                    return false;
                }
                if let Some(text) = event.text() {
                    platform.new_project.edit(field, text);
                }
            }
            Some(UiActionPayloadData::Value(_))
                if event.changed() == Some(UiPropertyId::VALUE) && event.authored_id() == "project-template-radio" =>
            {
                if let Some(template) = event.item_text_key() {
                    platform.new_project.edit("template", template);
                }
            }
            _ => return false,
        }
        true
    }

    pub fn publish(
        &mut self,
        commands: &mut UiPresentationCommands,
        document: UiDocumentInstanceId,
        window: u64,
        elements: &Elements,
        rows: &mut UICollectionRows,
    ) {
        let Some((draft, owner, busy)) = &self.previous else {
            return;
        };
        let open = draft.open && *owner == Some(window);
        if open {
            if let Some(dialog) = elements.get("new-project-dialog")
                && self.dialog != Some(dialog)
            {
                commands.open_modal(dialog, None);
                self.dialog = Some(dialog);
            }
        } else if let Some(dialog) = self.dialog.take() {
            commands.close_popup(dialog);
        }
        presentation::flag(commands, document, "new-project-editable", !busy);
        presentation::flag(commands, document, "new-project-has-error", !draft.error.is_empty());
        for (name, value) in [
            ("name", &draft.name),
            ("location", &draft.location),
            ("error", &draft.error),
        ] {
            presentation::text(commands, document, &format!("new-project-{name}"), value);
        }
        presentation::text(commands, document, "new-project-target", &draft.target_path());
        rows.publish(
            commands,
            document,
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
}
