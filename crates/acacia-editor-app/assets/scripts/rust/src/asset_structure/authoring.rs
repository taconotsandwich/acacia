use acacia_editor::{
    presentation::asset_structure::AssetStructurePanel, state::EditorPanelSnapshot,
};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui::script::{UiActionEvent, UiPresentationCommands};
use acacia_ui_api::{UiActionKind, UiActionPayloadData, UiDocumentInstanceId, UiPointerButton};

use crate::{actions, elements::Elements};

#[derive(Clone)]
struct Target {
    project: String,
    asset: String,
    element: String,
}

#[derive(Clone, Default)]
pub struct Authoring {
    target: Option<Target>,
}

impl Authoring {
    pub fn handle(
        &mut self,
        event: &UiActionEvent,
        session: &SessionHandle,
        elements: &Elements,
        commands: &mut UiPresentationCommands,
    ) -> Option<Result<(), String>> {
        let id = event.authored_id();
        if (id == "asset-structure"
            || event
                .action
                .collection_view
                .get()
                .is_some_and(|view| Some(view) == elements.get("asset-structure")))
            && event.kind() == UiActionKind::PointerDown
            && matches!(event.payload(), Some(UiActionPayloadData::Pointer(pointer)) if pointer.button == UiPointerButton::Secondary)
        {
            self.target = None;
            let element = event.item_text_key().unwrap_or_default().to_owned();
            let snapshot = session.read().snapshot;
            let panel = AssetStructurePanel::from_snapshot(&snapshot);
            if !panel.authorable || element.starts_with("unidentified:") {
                return Some(Ok(()));
            }
            let result = session.command({
                let element = element.clone();
                move |session| session.select_asset_structure_row(&element)
            })?;
            if result.is_success() {
                self.target = Some(Target {
                    project: snapshot.project_path.clone(),
                    asset: panel.asset_id,
                    element,
                });
            }
            return Some(actions::result(result));
        }
        let in_menu = event.action.collection_view.get().is_some_and(|view| {
            ["structure-menu", "structure-add-menu"]
                .iter()
                .any(|id| elements.get(id) == Some(view))
        });
        if !in_menu || id != "menu-command" {
            return None;
        }
        let key = event.item_text_key()?;
        if let Some(popup) = key.strip_prefix("submenu:") {
            if matches!(
                event.kind(),
                UiActionKind::PointerEnter | UiActionKind::Command
            ) {
                if let Some(popup) = elements.get(popup) {
                    commands.declare_access(event.source());
                    commands.open_popup(popup, Some(event.source()));
                }
                return Some(Ok(()));
            }
            return None;
        }
        if event.kind() != UiActionKind::Command {
            return None;
        }
        if let Some(popup) = elements.get("structure-menu") {
            commands.close_popup(popup);
        }
        self.choose(key, session)
    }

    pub(crate) fn cancel(&mut self) {
        self.target = None;
    }

    pub(crate) fn choose(
        &mut self,
        id: &str,
        session: &SessionHandle,
    ) -> Option<Result<(), String>> {
        let template = id.strip_prefix("structure-insert-").map(str::to_owned);
        if template.is_none()
            && !matches!(
                id,
                "structure-rename" | "structure-duplicate" | "structure-delete"
            )
        {
            return None;
        }
        let Some(target) = self.target.take() else {
            return Some(Err(
                "The asset structure menu has no editable target.".into()
            ));
        };
        let snapshot = session.read().snapshot;
        if snapshot.project_path != target.project || snapshot.selected_asset_id != target.asset {
            return Some(Err(
                "The selected asset changed; the menu action was discarded.".into(),
            ));
        }
        if id == "structure-rename" {
            let result = session.command(move |session| {
                let result = session.select_asset_structure_row(&target.element);
                if result.is_success() {
                    session.begin_ui_element_rename();
                }
                result
            })?;
            return Some(actions::result(result));
        }
        let duplicate = id == "structure-duplicate";
        Some(actions::result(session.command(move |session| {
            if let Some(template) = template {
                session
                    .insert_ui_document_template(&target.asset, &target.element, &template)
                    .0
            } else if duplicate {
                session
                    .duplicate_ui_element(&target.asset, &target.element)
                    .0
            } else {
                session.delete_ui_element(&target.asset, &target.element)
            }
        })?))
    }

    pub(crate) fn menu(&self, snapshot: &EditorPanelSnapshot) -> acacia_window::WindowMenu {
        use crate::menus::model::item;
        use acacia_window::{WindowMenu, WindowMenuEntry as Entry};
        let panel = AssetStructurePanel::from_snapshot(snapshot);
        let valid = self.target.as_ref().is_some_and(|target| {
            target.project == snapshot.project_path
                && target.asset == panel.asset_id
                && panel.authorable
                && !snapshot.play_session_state.is_active()
        });
        let editable = valid
            && self
                .target
                .as_ref()
                .is_some_and(|target| !target.element.is_empty());
        let mut add = WindowMenu::new(
            "structure-add-menu",
            "Add Element",
            [
                ("panel", "Panel"),
                ("label", "Label"),
                ("button", "Button"),
                ("image", "Image"),
                ("input", "Input"),
                ("toggle", "Toggle"),
                ("slider", "Slider"),
                ("video", "Video"),
            ]
            .into_iter()
            .map(|(template, label)| {
                item(
                    &format!("structure-insert-{template}"),
                    label,
                    valid,
                    None,
                    true,
                )
            })
            .collect(),
        );
        add.enabled = valid;
        WindowMenu::new(
            "structure-menu",
            "Asset Structure",
            vec![
                Entry::Menu(add),
                Entry::Separator,
                item("structure-rename", "Rename", editable, None, true),
                item("structure-duplicate", "Duplicate", editable, None, true),
                item("structure-delete", "Delete", editable, None, true),
            ],
        )
    }

    pub fn publish(
        &self,
        commands: &mut UiPresentationCommands,
        document: UiDocumentInstanceId,
        snapshot: &EditorPanelSnapshot,
        rows: &mut acacia_ui::script::UiCollectionRows,
    ) {
        let root = self.menu(snapshot);
        for popup in ["structure-menu", "structure-add-menu"] {
            let entries = crate::menus::find(std::slice::from_ref(&root), popup)
                .map(|menu| {
                    menu.entries
                        .iter()
                        .enumerate()
                        .map(|(index, entry)| crate::menus::row(index, entry, false))
                        .collect()
                })
                .unwrap_or_default();
            rows.publish(commands, document, popup, entries);
        }
    }
}
