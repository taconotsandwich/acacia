use acacia_editor::{presentation::assets::selected_asset, state::EditorPanelSnapshot};
use acacia_editor_host::{file_selection::FileSelection, session_thread::SessionHandle};
use acacia_ui_api::UIEvent;
use acacia_ui_mount::dom::Document;
use acacia_window::{WindowMenu, WindowMenuEntry as Entry, WindowMenuItem};

use crate::{
    actions,
    authoring::{self, EditorAuthoring},
    menus,
    platform::PlatformRequest,
    ui_event,
};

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
    /// Captures the asset or folder a context menu is raised on; the menu
    /// itself runs as the editor's menus do.
    pub fn handle(
        &mut self,
        event: &UIEvent,
        session: &SessionHandle,
        doc: &Document<'_>,
    ) -> Option<Result<(), crate::actions::ShellActionError>> {
        let in_browser = event.authored_id() == "asset-scroll"
            || event.authored_id() == "assets"
            || event
                .collection_view()
                .is_some_and(|view| Some(view) == doc.get_element_by_id("assets").map(|el| el.entity()));
        if in_browser && event.event_type() == "contextmenu" {
            self.target = None;
            let asset = ui_event::item_text_key(event)
                .and_then(|key| key.strip_prefix("asset:"))
                .map(str::to_owned);
            if let Some(asset) = &asset {
                let id = asset.clone();
                if let Err(error) = actions::result(session.command(move |session| session.select_asset(&id))?) {
                    return Some(Err(error));
                }
            }
            let snapshot = session.read().snapshot;
            self.target = Some(Target {
                project: snapshot.project_path.clone(),
                folder: snapshot.asset_browser_folder.clone(),
                asset: asset.and_then(|id| selected_asset(&snapshot).map(|asset| (id, asset.path.clone()))),
            });
            return Some(Ok(()));
        }
        None
    }

    pub(crate) fn cancel(&mut self) {
        self.target = None;
    }

    pub(crate) fn choose(
        &mut self,
        key: &str,
        session: &SessionHandle,
        authoring: &EditorAuthoring,
    ) -> Result<Option<PlatformRequest>, crate::actions::ShellActionError> {
        let snapshot = session.read().snapshot;
        let allowed = self.target.as_ref().is_some_and(|target| target.matches(&snapshot))
            && self
                .menu(&snapshot, authoring)
                .item(key)
                .is_some_and(|item| item.enabled);
        self.target = None;
        if !allowed {
            return Err(crate::actions::ShellActionError::refused(
                "The asset context changed; the menu action was discarded.",
            ));
        }
        execute(key, session)
    }

    pub(crate) fn menu(&self, snapshot: &EditorPanelSnapshot, authoring: &EditorAuthoring) -> WindowMenu {
        let valid = self.target.as_ref().is_some_and(|target| target.matches(snapshot));
        if let Some(target) = self.target.as_ref().filter(|target| target.asset.is_some()) {
            // Slint gates only Instantiate, on the asset kind; the session
            // refuses what Play or a missing world does not allow.
            let node_asset = selected_asset(snapshot).is_some_and(acacia_editor::authoring_source::is_node_asset);
            let asset_path = target.asset.as_ref().map(|(_, path)| path.as_str());
            let mut entries = vec![
                item("asset-open", "Open", valid),
                item("asset-reveal", "Reveal in File Manager", valid),
                item("asset-instantiate", "Instantiate", valid && node_asset),
                item("asset-reimport", "Reimport", valid),
                item("asset-move", "Move", valid),
                item("asset-delete", "Delete", valid),
            ];
            let declared: Vec<_> = authoring
                .declarations
                .asset_menus
                .iter()
                .filter(|entry| entry.matches_asset_path(asset_path))
                .collect();
            if !declared.is_empty() {
                entries.push(Entry::Separator);
                for entry in declared {
                    let label = entry.title.strip_prefix("Assets/").unwrap_or(&entry.title);
                    entries.push(item(
                        &format!("managed:{}", entry.command_id),
                        label,
                        valid && entry.enabled,
                    ));
                }
            }
            return WindowMenu::new("asset-context", "Asset", entries);
        }
        let capabilities = acacia_editor::project_capabilities::editor_package_capabilities_for_project(
            std::path::Path::new(&snapshot.project_path),
        );
        let mut root = menus::assets::menu(snapshot, capabilities);
        root.id = "asset-context".into();
        // The root stays enabled: the menu opens before the press that
        // raises it names its target, and its entries follow that target.
        scope(&mut root.entries, valid);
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

fn scope(entries: &mut [Entry], enabled: bool) {
    for entry in entries {
        match entry {
            Entry::Menu(menu) => {
                menu.enabled &= enabled;
                if menu.id == "menu-asset-create" {
                    menu.id = "asset-context-create".into();
                }
                if menu.id == "menu-data-assets" {
                    menu.id = "asset-context-data".into();
                }
                scope(&mut menu.entries, enabled);
            }
            Entry::Item(item) => item.enabled &= enabled,
            _ => {}
        }
    }
}

/// Hand the selected asset to the editor window that declares it opens it.
fn open_in_extension_window(session: &SessionHandle) -> Result<bool, crate::actions::ShellActionError> {
    let snapshot = session.read().snapshot;
    let Some(asset) = selected_asset(&snapshot).cloned() else {
        return Ok(false);
    };
    // No services means no extension windows, so the asset opens as a file.
    session
        .with_services(move |services| {
            services
                .open_asset_in_extension_window(&asset)
                .map_err(|error| crate::actions::ShellActionError::ExtensionService(Box::new(error)))
        })
        .unwrap_or(Ok(false))
}

pub(crate) fn execute(
    key: &str,
    session: &SessionHandle,
) -> Result<Option<PlatformRequest>, crate::actions::ShellActionError> {
    match key {
        "asset-open" | "asset-reveal" => {
            if key == "asset-open" && open_in_extension_window(session)? {
                return Ok(None);
            }
            // Slint does nothing without a selected asset source
            // (`asset_actions/edit.rs` 51-106).
            let Some((relative, path)) = session
                .with_session(|session| acacia_editor_host::file_selection::selected_asset_paths(session))
                .flatten()
            else {
                return Ok(None);
            };
            Ok(Some(PlatformRequest::AssetSource {
                relative,
                path,
                reveal: key == "asset-reveal",
            }))
        }
        "asset-move" => {
            let selection = session
                .with_session(|session| FileSelection::move_asset(session))
                .flatten()
                .ok_or_else(|| crate::actions::ShellActionError::refused("The asset source is unavailable."))?;
            Ok(Some(PlatformRequest::MoveAsset(selection)))
        }
        "import-asset" => Ok(Some(PlatformRequest::ImportAsset)),
        "asset-list" | "asset-grid" => {
            let list = key == "asset-list";
            session
                .with_session(move |session| session.presentation_mut().assets.set_list(list))
                .ok_or_else(|| crate::actions::ShellActionError::refused("The editor session stopped."))?;
            Ok(None)
        }
        "asset-reimport" => {
            let path = selected_asset(&session.read().snapshot)
                .map(|asset| asset.path.clone())
                .ok_or_else(|| crate::actions::ShellActionError::refused("The asset source is unavailable."))?;
            actions::result(
                session
                    .with_services(move |services| services.start_asset_import(&[path], true).result)
                    .ok_or(crate::actions::ShellActionError::ServicesUnavailable)?,
            )?;
            Ok(None)
        }
        "asset-instantiate" | "asset-delete" => {
            let delete = key == "asset-delete";
            actions::result(
                session
                    .command(move |session| {
                        if delete {
                            session.delete_selected_asset()
                        } else {
                            session.instantiate_selected_node_asset()
                        }
                    })
                    .ok_or_else(|| crate::actions::ShellActionError::refused("The editor session stopped."))?,
            )?;
            Ok(None)
        }
        _ => authoring::execute(key, session)
            .unwrap_or_else(|| Err(crate::actions::ShellActionError::refused("Unknown asset action.")))
            .map(|()| None),
    }
}
