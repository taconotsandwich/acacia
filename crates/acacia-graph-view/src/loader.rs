use acacia_app::{App, Plugin};
use acacia_loader::{AssetError, AssetLoader, AssetServer, LoadContext};

use crate::{GraphView, decode_graph_view_asset};

pub struct GraphViewLoader;

impl AssetLoader for GraphViewLoader {
    type Asset = GraphView;

    fn load(&self, bytes: &[u8], _context: &mut LoadContext) -> Result<Self::Asset, AssetError> {
        decode_graph_view_asset(bytes).map_err(|error| AssetError::Deserialize(error.to_string()))
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}

pub struct GraphViewPlugin;

impl Plugin for GraphViewPlugin {
    fn build(&self, app: &mut App) {
        app.world
            .resource_mut::<AssetServer>()
            .register_loader(GraphViewLoader);
    }
}
