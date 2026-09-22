use acacia_editor::{
    presentation::{asset_structure::AssetStructurePanel, inspector::InspectorPanel},
    session::InspectorNodeAction,
    state::EditorPanelSnapshot,
};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui::script::{UiActionEvent, UiCollectionRows, UiPresentationCommands};
use acacia_ui_api::{UiActionKind, UiActionPayloadData, UiDocumentInstanceId, UiPointerButton};
use acacia_window::{WindowMenu, WindowMenuEntry};

use crate::{actions, elements::Elements, menus::model::item};

const COMPONENT: &str = "inspector-component-menu";
const OVERRIDES: &str = "inspector-overrides-menu";

#[derive(Clone)]
enum Target {
    Component { component: String, script: bool },
    Overrides,
}

#[derive(Clone)]
struct Captured {
    stamp: String,
    target: Target,
}

#[derive(Clone, Default)]
pub struct Menus {
    target: Option<Captured>,
}

impl Menus {
    pub fn cancel(&mut self) {
        self.target = None;
    }

    pub fn handle(
        &mut self,
        event: &UiActionEvent,
        panel: &InspectorPanel,
        session: &SessionHandle,
        elements: &Elements,
        commands: &mut UiPresentationCommands,
    ) -> Option<Result<(), String>> {
        let id = event.authored_id();
        if event.kind() == UiActionKind::PopupClosed && matches!(id, COMPONENT | OVERRIDES) {
            self.cancel();
            return Some(Ok(()));
        }
        if event.kind() == UiActionKind::Command
            && id == "menu-command"
            && event.action.collection_view.get().is_some_and(|view| {
                [COMPONENT, OVERRIDES]
                    .iter()
                    .any(|name| elements.get(name) == Some(view))
            })
        {
            let result = self.choose(event.item_text_key()?, session);
            for popup in [COMPONENT, OVERRIDES]
                .into_iter()
                .filter_map(|name| elements.get(name))
            {
                commands.close_popup(popup);
            }
            return Some(result);
        }
        let snapshot = session.read().snapshot;
        if panel.target.target_type != "node"
            || snapshot.inspector_selection_count > 1
            || snapshot.play_session_state.is_active()
        {
            return None;
        }
        let secondary = event.kind() == UiActionKind::PointerDown
            && matches!(event.payload(), Some(UiActionPayloadData::Pointer(pointer))
                if pointer.button == UiPointerButton::Secondary);
        let (popup, target) = if id == "inspector-overrides"
            && event.kind() == UiActionKind::Command
            && snapshot.selected_is_node_instance
        {
            (OVERRIDES, Target::Overrides)
        } else if (id == "field-menu" && event.kind() == UiActionKind::Command) || secondary {
            let row = panel.rows.iter().find(|row| {
                Some(row.stamp.as_str()) == event.item_text_key()
                    && row.editor_kind == "section-header"
                    && row.is_removable
            })?;
            (
                COMPONENT,
                Target::Component {
                    component: row.component.clone(),
                    script: row.script,
                },
            )
        } else {
            return None;
        };
        self.target = Some(Captured {
            stamp: panel.target.stamp.clone(),
            target,
        });
        if let Some(popup) = elements.get(popup) {
            commands.declare_access(event.source());
            commands.open_popup(popup, Some(event.source()));
        }
        Some(Ok(()))
    }

    pub fn menu(&self, snapshot: &EditorPanelSnapshot, popup: &str) -> Option<WindowMenu> {
        let target = self.target.as_ref()?;
        let panel =
            InspectorPanel::from_snapshot(snapshot, &AssetStructurePanel::from_snapshot(snapshot));
        let enabled = target.stamp == panel.target.stamp
            && panel.target.target_type == "node"
            && snapshot.inspector_selection_count <= 1
            && !snapshot.play_session_state.is_active();
        let entries = match &target.target {
            Target::Component { component, script } if popup == COMPONENT => {
                let enabled = enabled
                    && panel.rows.iter().any(|row| {
                        &row.component == component
                            && row.script == *script
                            && row.editor_kind == "section-header"
                            && row.is_removable
                    });
                if *script {
                    vec![item(
                        "inspector-remove-script",
                        "Remove Script",
                        enabled,
                        None,
                        true,
                    )]
                } else {
                    vec![
                        item(
                            "inspector-reset-component",
                            "Reset Component",
                            enabled,
                            None,
                            true,
                        ),
                        item(
                            "inspector-remove-component",
                            "Remove Component",
                            enabled,
                            None,
                            true,
                        ),
                    ]
                }
            }
            Target::Overrides if popup == OVERRIDES => {
                let enabled = enabled && snapshot.selected_is_node_instance;
                vec![
                    item(
                        "inspector-source",
                        &format!(
                            "Source: {}",
                            snapshot
                                .selected_node_asset_path
                                .as_deref()
                                .unwrap_or_default()
                        ),
                        false,
                        None,
                        true,
                    ),
                    WindowMenuEntry::Separator,
                    item("inspector-apply", "Apply All to Asset", enabled, None, true),
                    item("inspector-revert", "Revert All", enabled, None, true),
                    WindowMenuEntry::Separator,
                    item("inspector-unpack", "Unpack Instance", enabled, None, true),
                ]
            }
            _ => return None,
        };
        Some(WindowMenu::new(popup, "Inspector", entries))
    }

    pub fn choose(&mut self, command: &str, session: &SessionHandle) -> Result<(), String> {
        let snapshot = session.read().snapshot;
        let popup = match self.target.as_ref().map(|target| &target.target) {
            Some(Target::Component { .. }) => COMPONENT,
            Some(Target::Overrides) => OVERRIDES,
            None => return Err("The inspector menu has no target.".into()),
        };
        let enabled = self.menu(&snapshot, popup).is_some_and(|menu| {
            menu.entries.iter().any(|entry|
                matches!(entry, WindowMenuEntry::Item(item) if item.id == command && item.enabled))
        });
        let target = self.target.take().unwrap();
        if !enabled {
            return Err("The inspector target changed; the menu action was discarded.".into());
        }
        let command = command.to_owned();
        session
            .command(move |session| {
                let action = match (&target.target, command.as_str()) {
                    (
                        Target::Component {
                            component,
                            script: false,
                        },
                        "inspector-reset-component",
                    ) => InspectorNodeAction::ResetComponent(component),
                    (
                        Target::Component {
                            component,
                            script: false,
                        },
                        "inspector-remove-component",
                    ) => InspectorNodeAction::RemoveComponent(component),
                    (
                        Target::Component {
                            component,
                            script: true,
                        },
                        _,
                    ) => InspectorNodeAction::DetachScript(component),
                    (Target::Overrides, "inspector-apply") => InspectorNodeAction::ApplyNodeAsset,
                    (Target::Overrides, "inspector-revert") => InspectorNodeAction::RevertAll,
                    (Target::Overrides, _) => InspectorNodeAction::UnpackNodeAsset,
                    _ => unreachable!("validated inspector menu command"),
                };
                session.act_on_inspector_node(&target.stamp, action)
            })
            .map(actions::result)
            .unwrap_or_else(|| Err("Editor session has stopped.".into()))
    }

    pub fn publish(
        &self,
        commands: &mut UiPresentationCommands,
        document: UiDocumentInstanceId,
        snapshot: &EditorPanelSnapshot,
        rows: &mut UiCollectionRows,
    ) {
        for popup in [COMPONENT, OVERRIDES] {
            let entries = self
                .menu(snapshot, popup)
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
