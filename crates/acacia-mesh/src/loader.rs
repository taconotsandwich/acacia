use acacia_binary::typed_payload;
use acacia_core::Asset;
use acacia_loader::{AssetError, AssetLoader, LoadContext};

use super::{Mesh, MeshPayload};

/// Loads a `Mesh` from Acacia mesh binary data.
pub struct MeshLoader;

impl AssetLoader for MeshLoader {
    type Asset = Mesh;

    fn load(&self, bytes: &[u8], _ctx: &mut LoadContext) -> Result<Mesh, AssetError> {
        let payload = typed_payload::decode::<MeshPayload>(Mesh::TYPE_NAME, bytes)
            .map_err(acacia_loader::engine::asset_error_from_binary)?;
        Ok(payload.into())
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}
