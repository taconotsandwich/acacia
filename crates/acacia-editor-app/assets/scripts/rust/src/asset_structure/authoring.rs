use acacia_editor::{
    presentation::asset_structure::AssetStructurePanel, state::EditorPanelSnapshot,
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
    }
}
