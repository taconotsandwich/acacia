use acacia_editor::state::AssetEntry;

pub type ThumbnailKey = (String, String);

/// A model whose top-level browser row can be rendered into a thumbnail. The
/// cache key is the row the user sees (`asset_id`, `import_action_sha256`); the
/// instance path is its `#node.acacia` fragment, whose real materials render
/// non-blank.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ImportedModelTarget {
    pub asset_id: String,
    pub import_action_sha256: String,
    pub instance_path: String,
}

impl ImportedModelTarget {
    pub(crate) fn key(&self) -> ThumbnailKey {
        (self.asset_id.clone(), self.import_action_sha256.clone())
    }
}

/// Every renderable-model target visible in the browser grid: a top-level (no
/// `#`) Mesh/Model entry that carries a `<path>#node.acacia` sibling. Mirrors the
/// drag-to-instantiate classifier's sibling rule (`classify_world_asset_drop`),
/// so a thumbnail shows exactly what a drop would place.
pub(crate) fn imported_model_targets(assets: &[AssetEntry]) -> Vec<ImportedModelTarget> {
    assets
        .iter()
        .filter(|asset| !asset.path.contains('#'))
        .filter(|asset| {
            matches!(
                asset.kind.as_str(),
                "acacia.mesh.mesh" | "acacia.asset.model"
            )
        })
        .filter_map(|asset| {
            let sibling = format!("{}#node.acacia", asset.path);
            assets
                .iter()
                .any(|other| other.path == sibling)
                .then(|| ImportedModelTarget {
                    asset_id: asset.id.clone(),
                    import_action_sha256: asset.import_action_sha256.clone(),
                    instance_path: sibling,
                })
        })
        .collect()
}

#[cfg(all(
    feature = "editor-package-acacia-tilemap3d",
    feature = "editor-package-acacia-rendering",
    feature = "editor-package-acacia-ui"
))]
mod tileset3d;
#[cfg(all(
    feature = "editor-package-acacia-tilemap3d",
    feature = "editor-package-acacia-rendering",
    feature = "editor-package-acacia-ui"
))]
pub(crate) use tileset3d::from_selected_model;
