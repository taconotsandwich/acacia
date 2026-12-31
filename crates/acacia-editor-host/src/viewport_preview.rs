use acacia_editor::authoring_source::{is_node_asset, node_asset_source_path};
use acacia_editor::presentation::preview::AssetPreviewSelection;

use acacia_core::AssetId;
use acacia_editor::session::EditorSession;
use acacia_editor::state::{AssetEntry, EditorPanelSnapshot, EditorStateError};
use acacia_node::{NodeData, NodeFile, NodeHeader, NodeSettings};

use crate::world_view::{WorldView, WorldViewError};
use acacia_editor::authoring_source::is_image_path;

use crate::viewport_preview_key::{ViewportPreviewKey, ViewportSourceStampError};

#[derive(Debug, thiserror::Error)]
pub enum ViewportPreviewError {
    #[error("viewport world serialize failed: {0}")]
    SerializeWorld(#[from] EditorStateError),

    #[error("Asset {asset_id} is not a Node asset source.")]
    NotNodeAssetSource { asset_id: String },

    #[error(transparent)]
    ReadNodeAsset(#[from] acacia_editor::authoring_source::NodeAssetReadError),

    #[error(transparent)]
    SourceStamp(#[from] ViewportSourceStampError),

    #[error(transparent)]
    WorldView(#[from] WorldViewError),

    #[error("{0}")]
    PackagePreview(#[source] Box<dyn std::error::Error + Send + Sync>),
}

struct ViewportPreviewWorld {
    key: ViewportPreviewKey,
    world: NodeFile,
    selection: Vec<String>,
}

fn preview_content_matches(active_key: Option<&ViewportPreviewKey>, preview_key: &ViewportPreviewKey) -> bool {
    active_key == Some(preview_key)
}

pub fn sync_authoring_viewport_preview(
    session: &EditorSession,
    renderer: &mut dyn WorldView,
    active_key: &mut Option<ViewportPreviewKey>,
) -> Result<bool, ViewportPreviewError> {
    let snapshot = session.snapshot();
    let (key, selection) = if session.has_world() {
        (ViewportPreviewKey::World, crate::world_view::view_selection(&snapshot))
    } else {
        (ViewportPreviewKey::Empty { context: "world" }, Vec::new())
    };
    // The key says which world the view shows, so a view that shows this
    // one is not handed it again: serializing it costs as much as the world
    // is large, on every frame the view draws.
    if preview_content_matches(active_key.as_ref(), &key) {
        renderer.set_selection(&selection);
        renderer.sync_snapshot(&snapshot);
        return Ok(false);
    }

    let world = authoring_world(session)?;
    renderer.set_selection(&selection);
    renderer.reload_world(&world)?;
    renderer.set_selection(&selection);
    renderer.sync_snapshot(&snapshot);
    *active_key = Some(key);
    Ok(true)
}

pub fn sync_asset_preview(
    selection: &AssetPreviewSelection,
    session: &EditorSession,
    renderer: &mut dyn WorldView,
    active_key: &mut Option<ViewportPreviewKey>,
) -> Result<bool, ViewportPreviewError> {
    let snapshot = session.snapshot();
    if let Some(changed) = sync_package_preview(selection, &snapshot, renderer, active_key)? {
        return Ok(changed);
    }
    let preview = asset_preview_world(selection, &snapshot)?;
    renderer.set_selection(&preview.selection);
    // Cleared on every call, even when the preview key is unchanged, so
    // switching away from a package world drops its element highlight.
    renderer.set_ui_selection_highlight(None);
    if preview_content_matches(active_key.as_ref(), &preview.key) {
        return Ok(false);
    }

    renderer.reload_world(&preview.world)?;
    renderer.set_selection(&preview.selection);
    *active_key = Some(preview.key);
    Ok(true)
}

pub fn asset_preview_uses_runtime_surface(key: &ViewportPreviewKey) -> bool {
    asset_preview_runtime_surface_size(key).is_some()
}

pub fn asset_preview_runtime_surface_size(key: &ViewportPreviewKey) -> Option<[u32; 2]> {
    match key {
        ViewportPreviewKey::PackageWorld { runtime_size, .. } => *runtime_size,
        _ => None,
    }
}

fn selected_asset_preview_asset(snapshot: &EditorPanelSnapshot) -> Option<&AssetEntry> {
    snapshot
        .assets
        .iter()
        .find(|asset| asset.id == snapshot.selected_asset_id)
}

pub fn selected_static_image_preview_asset(snapshot: &EditorPanelSnapshot) -> Option<&AssetEntry> {
    selected_asset_preview_asset(snapshot).filter(|asset| is_image_path(&asset.path))
}

pub fn static_image_preview_key(asset: &AssetEntry) -> ViewportPreviewKey {
    let sprite_guides =
        crate::sprite_preview::parse_sprite_preview_guides(asset).map_or_else(String::new, |guides| guides.signature());
    ViewportPreviewKey::StaticImage {
        asset_id: asset.id.clone(),
        source_path: asset.path.clone(),
        import_action_sha256: asset.import_action_sha256.clone(),
        sprite_guides,
    }
}

fn asset_preview_target_asset<'a>(
    selection: &AssetPreviewSelection,
    snapshot: &'a EditorPanelSnapshot,
) -> Option<&'a AssetEntry> {
    let structure_asset_id = &selection.asset_id;
    if !structure_asset_id.is_empty()
        && let Some(asset) = snapshot
            .assets
            .iter()
            .find(|asset| asset.id == *structure_asset_id && is_node_asset(asset))
    {
        return Some(asset);
    }
    selected_asset_preview_asset(snapshot).filter(|asset| is_node_asset(asset))
}

mod worlds;
use worlds::asset_preview_world;

/// The world the scene view shows outside Play: the open one, or an empty one
/// when none is open.
pub(crate) fn authoring_world(session: &EditorSession) -> Result<NodeFile, EditorStateError> {
    match session.to_node_file() {
        Err(EditorStateError::NoWorldDocument) => Ok(empty_viewport_preview_world("world").world),
        world => world,
    }
}

/// The preview a package draws for the selection, when one claims it: an
/// empty world, or markers the viewport frames when the subject changes.
fn sync_package_preview(
    selection: &AssetPreviewSelection,
    snapshot: &EditorPanelSnapshot,
    renderer: &mut dyn WorldView,
    active_key: &mut Option<ViewportPreviewKey>,
) -> Result<Option<bool>, ViewportPreviewError> {
    use acacia_editor::package::{PackageViewportPreview, PreviewSurface};

    // Markers draw on the 3D view; a package's own world draws on any view.
    let draws_3d = renderer.draws_3d();
    let Some(preview) = acacia_editor::package::viewport_previews(selection, snapshot).find(|preview| {
        draws_3d
            || matches!(
                preview,
                PackageViewportPreview::World { .. } | PackageViewportPreview::Failed(_)
            )
    }) else {
        return Ok(None);
    };
    match preview {
        PackageViewportPreview::Empty(context) => {
            renderer.set_ui_selection_highlight(None);
            let empty = empty_viewport_preview_world(context);
            if preview_content_matches(active_key.as_ref(), &empty.key) {
                return Ok(Some(false));
            }
            renderer.reload_world(&empty.world)?;
            renderer.set_selection(&[]);
            *active_key = Some(empty.key);
        }
        PackageViewportPreview::Markers {
            world,
            subject,
            content,
            markers,
        } => {
            renderer.set_ui_selection_highlight(None);
            let key = ViewportPreviewKey::Package {
                world,
                subject,
                content,
            };
            if preview_content_matches(active_key.as_ref(), &key) {
                return Ok(Some(false));
            }
            let frame = !key.preserves_framing(active_key.as_ref());
            renderer.reload_world(&empty_viewport_preview_world(world).world)?;
            renderer.set_selection(&[]);
            if let Some(markers) = markers() {
                renderer.show_preview_markers(&markers, frame);
            }
            *active_key = Some(key);
        }
        PackageViewportPreview::World {
            world,
            content,
            nodes,
            surface,
            highlight,
        } => {
            renderer.set_selection(&[]);
            // Kept in sync on every call, even when the key is unchanged.
            renderer.set_ui_selection_highlight(highlight);
            let runtime_size = match surface {
                PreviewSurface::Editor => None,
                PreviewSurface::Runtime { size } => Some(size),
            };
            let key = ViewportPreviewKey::PackageWorld {
                world,
                content,
                runtime_size,
            };
            if preview_content_matches(active_key.as_ref(), &key) {
                return Ok(Some(false));
            }
            if runtime_size.is_some() {
                renderer.reload_runtime_world(&nodes)?;
            } else {
                renderer.reload_world(&nodes)?;
            }
            renderer.set_selection(&[]);
            *active_key = Some(key);
        }
        PackageViewportPreview::Failed(error) => return Err(ViewportPreviewError::PackagePreview(error)),
    }
    Ok(Some(true))
}

fn empty_viewport_preview_world(context: &'static str) -> ViewportPreviewWorld {
    ViewportPreviewWorld {
        key: ViewportPreviewKey::Empty { context },
        world: NodeFile {
            header: NodeHeader {
                id: AssetId::from_stable_name("acacia://editor/viewport/empty-preview").value(),
                name: "Empty Viewport Preview".to_string(),
                format_version: acacia_node::NODE_FILE_FORMAT,
                settings: NodeSettings::default(),
            },
            nodes: vec![NodeData {
                id: AssetId::from_stable_name("acacia://editor/viewport/empty-preview/root").value(),
                name: "EmptyPreviewRoot".into(),
                order: 0,
                parent: None,
                dimension: Some("general".into()),
                transform_3d: None,
                transform_2d: None,
                components: acacia_binary::Table::new(),
                scripts: acacia_binary::Table::new(),
                refs: Default::default(),
                instance: None,
                overrides: None,
            }],
        },
        selection: Vec::new(),
    }
}

#[cfg(test)]
#[path = "tests/viewport_preview.rs"]
mod tests;
