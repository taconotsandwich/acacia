use std::path::Path;

use acacia_ecs::World;
use acacia_editor_play::{PlayError, PlayUiCanvasSnapshot};

#[cfg(feature = "editor-package-acacia-ui")]
use acacia_editor_play::{PlayUiDocumentSnapshot, PlayUiNodeSnapshot, PlayUiPseudoState};

use super::session::PlaySession;

#[cfg(feature = "editor-package-acacia-ui")]
use acacia_core::AssetId;
#[cfg(feature = "editor-package-acacia-ui")]
use acacia_loader::{AssetLoader, LoadContext};

#[cfg(feature = "editor-package-acacia-ui")]
pub(super) fn canvas_snapshots(
    session: &PlaySession,
) -> Result<Vec<PlayUiCanvasSnapshot>, PlayError> {
    let Some(store) = session
        .app
        .world
        .get_resource::<acacia_ui::UiDocumentStore>()
    else {
        return Ok(Vec::new());
    };
    let mut snapshots = Vec::new();
    for (entity, state) in store.iter() {
        let node_id = session.app.world.get_entity_id(*entity).ok_or_else(|| {
            PlayError::backend(format!(
                "live UICanvas entity {entity:?} has no node id for Game View mirroring"
            ))
        })?;
        snapshots.push(PlayUiCanvasSnapshot {
            node_id,
            document: snapshot_document(&state.dom),
        });
    }
    Ok(snapshots)
}

#[cfg(feature = "editor-package-acacia-ui")]
fn snapshot_document(dom: &acacia_ui::DomTree) -> PlayUiDocumentSnapshot {
    PlayUiDocumentSnapshot {
        root: dom.root,
        nodes: dom
            .nodes
            .iter()
            .map(|node| PlayUiNodeSnapshot {
                tag: node.tag.clone(),
                id: node.id.clone(),
                classes: node.classes.clone(),
                attributes: node.attributes.clone(),
                text_content: node.text_content.clone(),
                children: node.children.clone(),
                pseudo_state: PlayUiPseudoState {
                    hovered: node.pseudo_state.contains(acacia_ui::PseudoState::HOVER),
                    active: node.pseudo_state.contains(acacia_ui::PseudoState::ACTIVE),
                    focused: node.pseudo_state.contains(acacia_ui::PseudoState::FOCUS),
                },
                scroll_offset: node.scroll_offset,
            })
            .collect(),
    }
}

#[cfg(not(feature = "editor-package-acacia-ui"))]
pub(super) fn canvas_snapshots(
    _session: &PlaySession,
) -> Result<Vec<PlayUiCanvasSnapshot>, PlayError> {
    Ok(Vec::new())
}

#[cfg(feature = "editor-package-acacia-ui")]
pub(super) fn hydrate_documents_from_project(world: &mut World, project_root: &Path) -> usize {
    let pending: std::collections::HashSet<AssetId> = world
        .iter_all_instances::<acacia_ui::UICanvas>()
        .iter()
        .filter_map(|(_entity, canvas)| {
            let id = canvas.document.id();
            if id == AssetId::NIL || canvas.document.get().is_some() {
                None
            } else {
                Some(id)
            }
        })
        .collect();

    if pending.is_empty() {
        return 0;
    }

    let loader = acacia_ui::UIDocumentLoader;
    let mut loaded = 0;
    for asset_id in pending {
        let Some(bytes) = read_html_source_from_registry(project_root, asset_id) else {
            continue;
        };
        let mut ctx = LoadContext::new(asset_id);
        let document = match loader.load(&bytes, &mut ctx) {
            Ok(document) => document,
            Err(_) => continue,
        };
        let Some(assets) = world.get_resource_mut::<acacia_ui::UiDocumentAssets>() else {
            continue;
        };
        assets.insert(asset_id, document);
        loaded += 1;
    }
    loaded
}

#[cfg(not(feature = "editor-package-acacia-ui"))]
pub(super) fn hydrate_documents_from_project(_world: &mut World, _project_root: &Path) -> usize {
    0
}

#[cfg(feature = "editor-package-acacia-ui")]
fn read_html_source_from_registry(project_root: &Path, id: AssetId) -> Option<Vec<u8>> {
    let registry_text = std::fs::read_to_string(project_root.join("assets.registry")).ok()?;
    let registry = acacia_asset::AssetRegistry::from_toml(&registry_text).ok()?;
    let entry = registry.lookup(id)?;
    let ext = Path::new(&entry.path)
        .extension()
        .and_then(|value| value.to_str())?;
    if ext != "html" {
        return None;
    }
    let source = entry
        .key
        .as_ref()
        .filter(|key| key.scheme() == "project")
        .map(|key| project_root.join(key.path_without_scheme()))
        .unwrap_or_else(|| project_root.join(&entry.path));
    std::fs::read(source).ok()
}
