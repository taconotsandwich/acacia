use acacia_app::{App, Plugin};
use acacia_loader::{AssetError, AssetLoader, AssetServer, LoadContext};

use crate::{decode_graph_view_asset, GraphViewAsset};

pub struct GraphViewAssetLoader;

impl AssetLoader for GraphViewAssetLoader {
    type Asset = GraphViewAsset;

    fn load(&self, bytes: &[u8], _context: &mut LoadContext) -> Result<Self::Asset, AssetError> {
        decode_graph_view_asset(bytes).map_err(|error| AssetError::Deserialize(error.to_string()))
    }

    fn extensions(&self) -> &[&str] {
        &["acgv", "acaciagraphview"]
    }
}

pub struct GraphViewPlugin;

impl Plugin for GraphViewPlugin {
    fn build(&self, app: &mut App) {
        app.world
            .resource_mut::<AssetServer>()
            .register_loader(GraphViewAssetLoader);
    }
}
