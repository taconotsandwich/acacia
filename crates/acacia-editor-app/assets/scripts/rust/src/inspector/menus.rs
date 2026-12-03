use acacia_editor::{
    presentation::{asset_structure::AssetStructurePanel, inspector::InspectorPanel, options},
    session::InspectorNodeAction,
    state::EditorPanelSnapshot,
};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui_api::{UiActionPayloadData, UiEventId, UiEventPhase, UiPointerButton};
use acacia_ui_script::{UiActionEvent, UiPresentationCommands};
use acacia_window::{WindowMenu, WindowMenuEntry};

use crate::{actions, elements::Elements, menus::model::item};

const COMPONENT: &str = "inspector-component-menu";
const OVERRIDES: &str = "inspector-overrides-menu";
const MORE: &str = "inspector-more-menu";

#[derive(Clone)]
enum Target {
    Component { component: String, script: bool },
    Overrides,
    More,
}

#[derive(Clone)]
struct Captured {
    stamp: String,
    target: Target,
}

#[derive(Clone, Default)]
pub struct Menus {
    target: Option<Captured>,
    add_component: bool,
}

impl Menus {
    pub fn cancel(&mut self) {
        self.target = None;
    }

    pub fn take_add_component(&mut self) -> bool {
        std::mem::take(&mut self.add_component)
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
        if event.what() == (UiEventId::Popup, UiEventPhase::End) && matches!(id, COMPONENT | OVERRIDES | MORE) {
            self.cancel();
            return Some(Ok(()));
        }
        let snapshot = session.read().snapshot;
        if snapshot.play_session_state.is_active() {
            return None;
        }
        let (popup, target) = if id == "inspector-more"
            && event.what() == (UiEventId::Command, UiEventPhase::End)
            && panel.target.has_selection
        {
            (MORE, Target::More)
        } else {
            if panel.target.target_type != "node" || snapshot.inspector_selection_count > 1 {
                return None;
            }
            // As Slint's header, the menu opens from the title, not the chevron.
            let secondary = id == "field-fold"
                && event.what() == (UiEventId::Press, UiEventPhase::Start)
                && matches!(event.payload(), Some(UiActionPayloadData::Pointer(pointer))
                    if pointer.button == UiPointerButton::Secondary);
            if id == "inspector-overrides"
                && event.what() == (UiEventId::Command, UiEventPhase::End)
                && snapshot.selected_is_node_instance
            {
                (OVERRIDES, Target::Overrides)
            } else if (id == "field-menu" && event.what() == (UiEventId::Command, UiEventPhase::End)) || secondary {
                let row = panel.rows.iter().find(|row| {
                    Some(row.key.as_str()) == event.item_text_key()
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
            }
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
        let panel = InspectorPanel::from_snapshot(snapshot, &AssetStructurePanel::from_snapshot(snapshot));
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
                    vec![item("inspector-remove-script", "Remove Script", enabled, None, true)]
                } else {
                    vec![
                        item("inspector-reset-component", "Reset Component", enabled, None, true),
                        item("inspector-remove-component", "Remove Component", enabled, None, true),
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
                            snapshot.selected_node_asset_path.as_deref().unwrap_or_default()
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
            Target::More if popup == MORE => {
                let base_enabled = target.stamp == panel.target.stamp
                    && panel.target.has_selection
                    && !snapshot.play_session_state.is_active();
                let mut entries = vec![
                    check_item(
                        "inspector-more-lock",
                        "Lock Inspector",
                        base_enabled,
                        snapshot.inspector_locked,
                    ),
                    check_item(
                        "inspector-more-debug",
                        "Debug Inspector",
                        base_enabled,
                        snapshot.inspector_debug,
                    ),
                ];
                if panel.target.target_type == "node" && snapshot.inspector_selection_count <= 1 {
                    let can_add = !options::component_options(snapshot, "").is_empty()
                        || options::component_picker_needs_build(snapshot);
                    entries.push(WindowMenuEntry::Separator);
                    entries.push(item(
                        "inspector-more-add-component",
                        "Add Component…",
                        base_enabled && can_add,
                        None,
                        true,
                    ));
                }
                entries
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
            Some(Target::More) => MORE,
            None => return Err("The inspector menu has no target.".into()),
        };
        let enabled = self.menu(&snapshot, popup).is_some_and(|menu| {
            menu.entries
                .iter()
                .any(|entry| matches!(entry, WindowMenuEntry::Item(item) if item.id == command && item.enabled))
        });
        let target = self.target.take().unwrap();
        if !enabled {
            return Err("The inspector target changed; the menu action was discarded.".into());
        }
        if matches!(target.target, Target::More) {
            return match command {
                "inspector-more-lock" => {
                    let locked = !snapshot.inspector_locked;
                    session
                        .command(move |session| session.set_inspector_locked(locked))
                        .map(actions::result)
                        .unwrap_or_else(|| Err("Editor session has stopped.".into()))
                }
                "inspector-more-debug" => {
                    let debug = !snapshot.inspector_debug;
                    session
                        .command(move |session| session.set_inspector_debug(debug))
                        .map(actions::result)
                        .unwrap_or_else(|| Err("Editor session has stopped.".into()))
                }
                "inspector-more-add-component" => {
                    self.add_component = true;
                    Ok(())
                }
                _ => unreachable!("validated inspector menu command"),
            };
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
}

fn check_item(id: &str, label: &str, enabled: bool, checked: bool) -> WindowMenuEntry {
    let mut entry = item(id, label, enabled, None, true);
    if let WindowMenuEntry::Item(menu_item) = &mut entry {
        menu_item.checked = Some(checked);
    }
    entry
}
