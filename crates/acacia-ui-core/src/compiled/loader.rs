use super::CompiledUIDocument;
use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};

/// Loads the compiled bytes an import wrote into the document a canvas mounts.
pub struct CompiledUIDocumentLoader;

impl AssetLoader for CompiledUIDocumentLoader {
    type Asset = CompiledUIDocument;

    fn load(&self, bytes: &[u8], _ctx: &mut LoadContext) -> Result<CompiledUIDocument, AssetError> {
        let compiled =
            CompiledUIDocument::from_bytes(bytes).map_err(|error| AssetError::Deserialize(error.to_string()))?;
        Ok(compiled)
    }

    fn extensions(&self) -> &[&str] {
        &["html"]
    }
}
