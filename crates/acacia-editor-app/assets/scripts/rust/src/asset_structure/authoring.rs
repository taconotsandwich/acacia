use acacia_editor::{
    presentation::asset_structure::AssetStructurePanel, state::EditorPanelSnapshot,
};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui::script::UiActionEvent;
use acacia_ui_api::{UiActionPayloadData, UiEventId, UiEventPhase, UiPointerButton};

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
    /// Captures the element a context menu is raised on; the menu itself
    /// runs as the editor's menus do.
    pub fn handle(
        &mut self,
        event: &UiActionEvent,
        session: &SessionHandle,
        elements: &Elements,
    ) -> Option<Result<(), String>> {
        if (event.authored_id() == "asset-structure"
            || event
                .action
                .collection_view
                .get()
                .is_some_and(|view| Some(view) == elements.get("asset-structure")))
            && event.what() == (UiEventId::Press, UiEventPhase::Start)
            && matches!(event.payload(), Some(UiActionPayloadData::Pointer(pointer)) if pointer.button == UiPointerButton::Secondary)
        {
            self.target = None;
            let snapshot = session.read().snapshot;
            let panel = AssetStructurePanel::from_snapshot(&snapshot);
            if !panel.authorable {
                return Some(Ok(()));
            }
            // Slint selects the row's own id, which is empty for a row without
            // one, as it is for the space below the rows: the menu then acts on
            // the document's body.
            let element = event
                .item_text_key()
                .filter(|key| !key.starts_with("unidentified:"))
                .unwrap_or_default()
                .to_owned();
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
        None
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
                    session.begin_asset_element_rename();
                }
                result
            })?;
            return Some(actions::result(result));
        }
        let duplicate = id == "structure-duplicate";
        Some(actions::result(session.command(move |session| {
            if let Some(template) = template {
                session.edit_asset_structure(
                    &target.asset,
                    acacia_editor::package::AssetStructureAction::Insert {
                        parent: &target.element,
                        template: &template,
                    },
                )
            } else if duplicate {
                session.edit_asset_structure(
                    &target.asset,
                    acacia_editor::package::AssetStructureAction::Duplicate(&target.element),
                )
            } else {
                session.edit_asset_structure(
                    &target.asset,
                    acacia_editor::package::AssetStructureAction::Delete(&target.element),
                )
            }
        })?))
    }

    /// The menu a press on the structure raises. It is disabled, so it does
    /// not open, while the structure cannot be authored: Slint's rows and
    /// background show no menu then.
    pub(crate) fn menu(&self, snapshot: &EditorPanelSnapshot) -> acacia_window::WindowMenu {
        use crate::menus::model::item;
        use acacia_window::{WindowMenu, WindowMenuEntry as Entry};
        let panel = AssetStructurePanel::from_snapshot(snapshot);
        let valid = self.target.as_ref().is_some_and(|target| {
            target.project == snapshot.project_path
                && target.asset == panel.asset_id
                && panel.authorable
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
        let mut menu = WindowMenu::new(
            "structure-menu",
            "Asset Structure",
            vec![
                Entry::Menu(add),
                Entry::Separator,
                item("structure-rename", "Rename", editable, None, true),
                item("structure-duplicate", "Duplicate", editable, None, true),
                Entry::Separator,
                item("structure-delete", "Delete", editable, None, true),
            ],
        );
        menu.enabled = panel.authorable;
        menu
    }
}
