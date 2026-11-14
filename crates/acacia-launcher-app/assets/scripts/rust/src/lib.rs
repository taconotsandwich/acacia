#![forbid(unsafe_code)]

use acacia_script_rs::{ScriptCtx, Update, script};
use acacia_ui::script::{
    UiActionEvent, UiCollectionRows, UiPresentationCommands, UiPresentationSnapshot, arena_str,
};
use acacia_ui_api::{UiActionId, UiActionPayloadData, UiDocumentInstanceId, UiPropertyId};

mod presentation;
pub mod state;
use state::LauncherState;

const COMMANDS: &[&str] = &[
    "refresh",
    "new-project",
    "cancel-create",
    "template",
    "package",
    "apply-root",
    "browse-root",
    "browse-external",
    "add-existing",
    "create-project",
    "open-editor",
    "reveal",
    "delete-project",
    "project-select",
];

#[script(access(
    resource_read(UiPresentationSnapshot),
    resource_write(LauncherState, UiPresentationCommands),
    event_read(UiActionEvent)
))]
#[derive(Clone, Default)]
pub struct LauncherShell {
    document: Option<(UiDocumentInstanceId, u32)>,
    revision: u64,
    last_action: u64,
    collections: UiCollectionRows,
}

impl Update for LauncherShell {
    fn update(&mut self, cx: &mut ScriptCtx) {
        let canvas = cx.entity();
        let document = cx
            .resource::<UiPresentationSnapshot>()
            .and_then(|snapshot| {
                snapshot
                    .documents()
                    .iter()
                    .find(|document| document.canvas == canvas)
                    .map(|document| (document.document_instance, document.generation))
            });
        let Some(document) = document else {
            return;
        };
        let events: Vec<_> = cx
            .events::<UiActionEvent>()
            .iter()
            .filter(|event| event.canvas == canvas && event.sequence() > self.last_action)
            .cloned()
            .collect();
        let Some(mut state) = cx.resource_mut::<LauncherState>() else {
            return;
        };
        state.poll();
        for event in events {
            self.last_action = event.sequence();
            match event.payload() {
                Some(UiActionPayloadData::Command(command)) => {
                    if let Some(name) = COMMANDS
                        .iter()
                        .find(|name| command.action == UiActionId::from_name(name))
                    {
                        if *name == "project-select" {
                            if let Some(key) = event.item_text_key() {
                                state.select(key);
                            }
                        } else {
                            state.command(name, event.item_text_key());
                        }
                    }
                }
                Some(UiActionPayloadData::Value(_))
                    if event.changed() == Some(UiPropertyId::TEXT) =>
                {
                    if let Some(text) = event.text() {
                        match event.authored_id() {
                            "project-name" => {
                                state.project_name = text.into();
                                state.create_error.clear();
                            }
                            "root-input" | "create-root-input" => {
                                state.project_root_input = text.into()
                            }
                            "external-path" => state.external_path = text.into(),
                            "package-filter" => state.controller.filter_packages(text),
                            _ => continue,
                        }
                        state.revision += 1;
                    }
                }
                Some(UiActionPayloadData::Value(_))
                    if matches!(
                        event.changed(),
                        Some(UiPropertyId::SELECTED_INDEX | UiPropertyId::SELECTED_KEYS)
                    ) && event.authored_id() == "graphics-backend" =>
                {
                    let key = event
                        .keys()
                        .and_then(|keys| keys.into_iter().next())
                        .and_then(|key| arena_str(event.arena(), key.text));
                    if let Some(key) = key {
                        state.choose_graphics_backend(key);
                    }
                }
                _ => {}
            }
        }
        if self.document == Some(document) && self.revision == state.revision {
            return;
        }
        let view = presentation::View::from_state(&state);
        self.revision = state.revision;
        drop(state);
        let Some(mut commands) = cx.resource_mut::<UiPresentationCommands>() else {
            return;
        };
        if self.document != Some(document) {
            self.collections.clear();
        }
        view.publish(&mut commands, document.0, &mut self.collections);
        self.document = Some(document);
    }
}
