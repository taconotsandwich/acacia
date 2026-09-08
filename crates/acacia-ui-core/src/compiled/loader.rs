use super::CompiledUiDocument;
use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};

/// Loads the compiled bytes an import wrote into the document a canvas mounts.
pub struct CompiledUiDocumentLoader;

impl AssetLoader for CompiledUiDocumentLoader {
    type Asset = CompiledUiDocument;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<CompiledUiDocument, AssetError> {
        let compiled = CompiledUiDocument::from_bytes(bytes).map_err(|error| {
            // Nothing downstream can say why. The canvas that asked for this
            // document simply never mounts, and a canvas that never mounts
            // draws nothing -- the whole failure reaches a player as a blank
            // window. The reason is known here and only here, so this is
            // where it is written. Who was waiting for it is the mounting
            // pass's line to write.
            tracing::error!(
                target: "acacia_ui::document",
                "UI document {} will not load: {error}",
                ctx.asset_id
            );
            AssetError::Deserialize(error.to_string())
        })?;
        Ok(compiled)
    }

    fn extensions(&self) -> &[&str] {
        &["html"]
    }
}
