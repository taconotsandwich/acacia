use acacia_editor::{
    presentation::{
        asset_structure::AssetStructurePanel,
        rename::{RenameKind, RenameSession},
    },
    state::EditorPanelSnapshot,
};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui::script::{UiActionEvent, UiPresentationCommands};
use acacia_ui_api::{UiActionKind, UiActionPayloadData, UiDocumentInstanceId, UiPointerButton};

use crate::{actions, elements::Elements, presentation};

#[derive(Clone)]
struct Target {
    project: String,
    asset: String,
    element: String,
}

#[derive(Clone, Default)]
pub struct Authoring {
    target: Option<Target>,
    focus_rename: bool,
    draft: Option<(RenameSession, String)>,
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
        if id == "structure-add"
            && matches!(
                event.kind(),
                UiActionKind::PointerEnter | UiActionKind::Command
            )
        {
            if let Some(popup) = elements.get("structure-add-menu") {
                commands.declare_access(event.source());
                commands.open_popup(popup, Some(event.source()));
            }
            return Some(Ok(()));
        }
        if id == "structure-rename-input" {
            let snapshot = session.read().snapshot;
            let rename = RenameSession::ui_element(&snapshot, &snapshot.selected_asset_id).cloned();
            if rename
                .as_ref()
                .is_some_and(|rename| event.item_text_key() != Some(rename.target.as_str()))
            {
                return Some(Ok(()));
            }
            match event.kind() {
                UiActionKind::TextChanged => {
                    let rename = rename?;
                    self.draft = Some((rename, event.text()?.to_owned()));
                }
                UiActionKind::Submit | UiActionKind::Blur => {
                    let Some(rename) = rename else {
                        self.draft = None;
                        return Some(Ok(()));
                    };
                    let text = self
                        .draft
                        .take()
                        .filter(|(edit, _)| edit == &rename)
                        .map_or_else(|| rename.text.clone(), |(_, text)| text);
                    return Some(actions::result(session.command(move |session| {
                        session.finish_ui_element_rename(&rename.document, &rename.target, &text)
                    })?));
                }
                UiActionKind::Cancel => {
                    self.draft = None;
                    if let Some(rename) = rename {
                        session.with_session(move |session| {
                            session.cancel_rename(RenameKind::UiElement, &rename.target)
                        })?;
                    }
                }
                _ => return None,
            }
            return Some(Ok(()));
        }
        if !matches!(event.payload(), Some(UiActionPayloadData::Command(_))) {
            return None;
        }
        let template = id.strip_prefix("structure-insert-").map(str::to_owned);
        if template.is_none()
            && !matches!(
                id,
                "structure-rename" | "structure-duplicate" | "structure-delete"
            )
        {
            return None;
        }
        if let Some(popup) = elements.get("structure-menu") {
            commands.close_popup(popup);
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
            self.focus_rename = result.is_success();
            self.draft = None;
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

    pub fn publish(
        &mut self,
        commands: &mut UiPresentationCommands,
        document: UiDocumentInstanceId,
        snapshot: &EditorPanelSnapshot,
        elements: &Elements,
    ) {
        let panel = AssetStructurePanel::from_snapshot(snapshot);
        let valid = self.target.as_ref().is_some_and(|target| {
            target.project == snapshot.project_path
                && target.asset == panel.asset_id
                && panel.authorable
                && !snapshot.play_session_state.is_active()
        });
        presentation::flag(commands, document, "structure-can-insert", valid);
        presentation::flag(
            commands,
            document,
            "structure-can-edit",
            valid
                && self
                    .target
                    .as_ref()
                    .is_some_and(|target| !target.element.is_empty()),
        );
        if self.focus_rename {
            if let (Some(rename), Some(tree)) = (
                RenameSession::ui_element(snapshot, &panel.asset_id),
                elements.get("asset-structure"),
            ) {
                let key = commands.text_key(&rename.target);
                commands.try_focus_collection_item(tree, key, "structure-rename-input");
                self.focus_rename = false;
            }
        }
    }
}
