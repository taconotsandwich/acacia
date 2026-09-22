use acacia_editor::{presentation::assets::selected_asset, state::EditorPanelSnapshot};
use acacia_editor_host::{file_selection::FileSelection, session_thread::SessionHandle};
use acacia_ui::script::{UiActionEvent, UiCollectionRows, UiPresentationCommands};
use acacia_ui_api::{UiActionKind, UiActionPayloadData, UiDocumentInstanceId, UiPointerButton};
use acacia_window::{WindowMenu, WindowMenuEntry as Entry, WindowMenuItem};

use crate::{actions, authoring, elements::Elements, menus, platform::PlatformRequest};

const POPUPS: [&str; 4] = [
    "asset-context",
    "asset-context-create",
    "asset-context-data",
    "asset-context-view",
];

#[derive(Clone)]
struct Target {
    project: String,
    folder: String,
    asset: Option<(String, String)>,
}

impl Target {
    fn matches(&self, snapshot: &EditorPanelSnapshot) -> bool {
        self.project == snapshot.project_path
            && self.folder == snapshot.asset_browser_folder
            && self.asset.as_ref().is_none_or(|(id, path)| {
                snapshot.selected_asset_id == *id
                    && snapshot
                        .assets
                        .iter()
                        .any(|asset| asset.id == *id && asset.path == *path)
            })
    }
}

#[derive(Clone, Default)]
pub struct AssetActions {
    target: Option<Target>,
}

impl AssetActions {
    pub fn handle(
        &mut self,
        event: &UiActionEvent,
        session: &SessionHandle,
        elements: &Elements,
        commands: &mut UiPresentationCommands,
    ) -> Option<Result<Option<PlatformRequest>, String>> {
        let in_browser = event.authored_id() == "asset-scroll"
            || event.authored_id() == "assets"
            || event
                .action
                .collection_view
                .get()
                .is_some_and(|view| Some(view) == elements.get("assets"));
        if in_browser
            && event.kind() == UiActionKind::PointerDown
            && matches!(event.payload(), Some(UiActionPayloadData::Pointer(pointer))
                if pointer.button == UiPointerButton::Secondary)
        {
            self.target = None;
            let asset = event
                .item_text_key()
                .and_then(|key| key.strip_prefix("asset:"))
                .map(str::to_owned);
            if let Some(asset) = &asset {
                let id = asset.clone();
                if let Err(error) =
                    actions::result(session.command(move |session| session.select_asset(&id))?)
                {
                    return Some(Err(error));
                }
            }
            let snapshot = session.read().snapshot;
            self.target = Some(Target {
                project: snapshot.project_path.clone(),
                folder: snapshot.asset_browser_folder.clone(),
                asset: asset
                    .and_then(|id| selected_asset(&snapshot).map(|asset| (id, asset.path.clone()))),
            });
            return Some(Ok(None));
        }
        if event.authored_id() != "menu-command"
            || !event
                .action
                .collection_view
                .get()
                .is_some_and(|view| POPUPS.iter().any(|name| elements.get(name) == Some(view)))
        {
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
                return Some(Ok(None));
            }
            return None;
        }
        if event.kind() != UiActionKind::Command {
            return None;
        }
        if let Some(popup) = elements.get("asset-context") {
            commands.close_popup(popup);
        }
        Some(self.choose(key, session))
    }

    pub(crate) fn cancel(&mut self) {
        self.target = None;
    }

    pub(crate) fn choose(
        &mut self,
        key: &str,
        session: &SessionHandle,
    ) -> Result<Option<PlatformRequest>, String> {
        let snapshot = session.read().snapshot;
        let allowed = self
            .target
            .as_ref()
            .is_some_and(|target| target.matches(&snapshot))
            && self
                .menu(&snapshot)
                .item(key)
                .is_some_and(|item| item.enabled);
        self.target = None;
        if !allowed {
            return Err("The asset context changed; the menu action was discarded.".into());
        }
        execute(key, session)
    }

    pub fn publish(
        &self,
        commands: &mut UiPresentationCommands,
        document: UiDocumentInstanceId,
        snapshot: &EditorPanelSnapshot,
        rows: &mut UiCollectionRows,
    ) {
        let root = self.menu(snapshot);
        for popup in POPUPS {
            let records = menus::find(std::slice::from_ref(&root), popup)
                .map(|menu| {
                    menu.entries
                        .iter()
                        .enumerate()
                        .map(|(index, entry)| menus::row(index, entry, false))
                        .collect()
                })
                .unwrap_or_default();
            rows.publish(commands, document, popup, records);
        }
    }

    pub(crate) fn menu(&self, snapshot: &EditorPanelSnapshot) -> WindowMenu {
        let valid = self
            .target
            .as_ref()
            .is_some_and(|target| target.matches(snapshot));
        let editing = valid && !snapshot.play_session_state.is_active();
        if self
            .target
            .as_ref()
            .is_some_and(|target| target.asset.is_some())
        {
            let node_asset =
                selected_asset(snapshot).is_some_and(|asset| asset.kind == "acacia.node.nodeasset");
            return WindowMenu::new(
                "asset-context",
                "Asset",
                vec![
                    item("asset-open", "Open", valid),
                    item("asset-reveal", "Reveal in File Manager", valid),
                    item(
                        "asset-instantiate",
                        "Instantiate",
                        editing && node_asset && snapshot.can_save_world,
                    ),
                    item("asset-reimport", "Reimport", editing),
                    item("asset-move", "Move", editing),
                    item("asset-delete", "Delete", editing),
                ],
            );
        }
        let capabilities =
            acacia_editor::project_capabilities::editor_package_capabilities_for_project(
                std::path::Path::new(&snapshot.project_path),
            );
        let mut root = menus::assets::menu(snapshot, capabilities);
        root.id = "asset-context".into();
        scope(&mut root, valid);
        root.entries.push(Entry::Separator);
        root.entries.push(Entry::Menu(WindowMenu::new(
            "asset-context-view",
            "View",
            vec![
                item(
                    "asset-grid",
                    "Thumbnail Grid",
                    valid && snapshot.presentation.assets.is_list(),
                ),
                item(
                    "asset-list",
                    "Dense List",
                    valid && !snapshot.presentation.assets.is_list(),
                ),
            ],
        )));
        root
    }
}

fn item(id: &str, label: &str, enabled: bool) -> Entry {
    Entry::Item(WindowMenuItem::new(id, label, enabled))
}

fn scope(menu: &mut WindowMenu, enabled: bool) {
    menu.enabled &= enabled;
    if menu.id == "menu-asset-create" {
        menu.id = "asset-context-create".into();
    }
    if menu.id == "menu-data-assets" {
        menu.id = "asset-context-data".into();
    }
    for entry in &mut menu.entries {
        match entry {
            Entry::Menu(menu) => scope(menu, enabled),
            Entry::Item(item) => item.enabled &= enabled,
            _ => {}
        }
    }
}

fn execute(key: &str, session: &SessionHandle) -> Result<Option<PlatformRequest>, String> {
    match key {
        "asset-open" | "asset-reveal" => {
            let paths = session
                .with_session(|session| {
                    acacia_editor_host::file_selection::selected_asset_paths(session)
                })
                .flatten()
                .ok_or("The asset source is unavailable.")?;
            Ok(Some(PlatformRequest::AssetSource {
                path: paths.1,
                reveal: key == "asset-reveal",
            }))
        }
        "asset-move" => {
            let selection = session
                .with_session(|session| FileSelection::move_asset(session))
                .flatten()
                .ok_or("The asset source is unavailable.")?;
            Ok(Some(PlatformRequest::MoveAsset(selection)))
        }
        "import-asset" => Ok(Some(PlatformRequest::ImportAsset)),
        "asset-list" | "asset-grid" => {
            let list = key == "asset-list";
            session
                .with_session(move |session| session.presentation_mut().assets.set_list(list))
                .ok_or("The editor session stopped.")?;
            Ok(None)
        }
        "asset-instantiate" | "asset-reimport" | "asset-delete" => {
            let key = key.to_owned();
            actions::result(
                session
                    .command(move |session| match key.as_str() {
                        "asset-instantiate" => session.instantiate_selected_node_asset(),
                        "asset-delete" => session.delete_selected_asset(),
                        _ => session.reimport_asset(&session.snapshot().selected_asset_id),
                    })
                    .ok_or("The editor session stopped.")?,
            )?;
            Ok(None)
        }
        _ => authoring::execute(key, session)
            .unwrap_or_else(|| Err("Unknown asset action.".into()))
            .map(|()| None),
    }
}

impl crate::EditorShell {
    pub(super) fn asset_context_event(
        &mut self,
        event: &UiActionEvent,
        cx: &mut acacia_script_rs::ScriptCtx,
        session: &SessionHandle,
    ) -> Option<Result<(), String>> {
        let result = cx
            .resource_mut::<UiPresentationCommands>()
            .and_then(|mut commands| {
                self.asset_actions
                    .handle(event, session, &self.elements, &mut commands)
            })?;
        Some(result.map(|request| {
            if let Some(request) = request {
                if let Some(mut platform) = cx.resource_mut::<crate::platform::EditorPlatform>() {
                    platform.requests.push(request);
                }
            }
        }))
    }
}
