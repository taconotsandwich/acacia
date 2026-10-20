use super::CompiledUiDocument;
use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};

/// Loads the compiled bytes an import wrote into the document a canvas mounts.
pub struct CompiledUiDocumentLoader;

impl AssetLoader for CompiledUiDocumentLoader {
    type Asset = CompiledUiDocument;

    fn load(&self, bytes: &[u8], _ctx: &mut LoadContext) -> Result<CompiledUiDocument, AssetError> {
        let compiled = CompiledUiDocument::from_bytes(bytes)
            .map_err(|error| AssetError::Deserialize(error.to_string()))?;
        Ok(compiled)
    }

    fn extensions(&self) -> &[&str] {
        &["html"]
    }
}
