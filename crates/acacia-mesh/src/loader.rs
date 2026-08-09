use acacia_binary::typed_payload;
use acacia_loader::{AssetError, AssetLoader, LoadContext};

use super::{Mesh, MeshPayload, MESH_PAYLOAD_TYPE};

/// Loads a `Mesh` from Acacia mesh binary data.
pub struct MeshLoader;

impl AssetLoader for MeshLoader {
    type Asset = Mesh;

    fn load(&self, bytes: &[u8], _ctx: &mut LoadContext) -> Result<Mesh, AssetError> {
        let payload = typed_payload::decode::<MeshPayload>(MESH_PAYLOAD_TYPE, bytes)?;
        Ok(payload.into())
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}
