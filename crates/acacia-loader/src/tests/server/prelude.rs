use super::*;
use crate::catalog::TomlCatalog;
use crate::handle::HandleState;
use crate::loader::LoadContext;
use crate::provider::MemoryProvider;

struct TextAsset {
    content: String,
}
impl acacia_core::Resource for TextAsset {}
impl Asset for TextAsset {
    const TYPE_NAME: &'static str = "TextAsset";
}

struct OtherAsset;
impl acacia_core::Resource for OtherAsset {}
impl Asset for OtherAsset {
    const TYPE_NAME: &'static str = "OtherAsset";
}

struct Image;
impl acacia_core::Resource for Image {}
impl Asset for Image {
    const TYPE_NAME: &'static str = "Image";
}

struct TextLoader;
impl AssetLoader for TextLoader {
    type Asset = TextAsset;
    fn load(&self, bytes: &[u8], _ctx: &mut LoadContext) -> Result<TextAsset, AssetError> {
        let content = String::from_utf8(bytes.to_vec())
            .map_err(|e| AssetError::Deserialize(e.to_string()))?;
        Ok(TextAsset { content })
    }
    fn extensions(&self) -> &[&str] {
        &["txt"]
    }
}

struct OtherLoader;
impl AssetLoader for OtherLoader {
    type Asset = OtherAsset;
    fn load(&self, _bytes: &[u8], _ctx: &mut LoadContext) -> Result<OtherAsset, AssetError> {
        Ok(OtherAsset)
    }
    fn extensions(&self) -> &[&str] {
        &["other"]
    }
}

struct ExtALoader;
impl AssetLoader for ExtALoader {
    type Asset = TextAsset;
    fn load(&self, bytes: &[u8], _ctx: &mut LoadContext) -> Result<TextAsset, AssetError> {
        let content = String::from_utf8(bytes.to_vec())
            .map_err(|e| AssetError::Deserialize(e.to_string()))?;
        Ok(TextAsset {
            content: format!("a:{content}"),
        })
    }
    fn extensions(&self) -> &[&str] {
        &["a"]
    }
}

struct ExtBLoader;
impl AssetLoader for ExtBLoader {
    type Asset = TextAsset;
    fn load(&self, bytes: &[u8], _ctx: &mut LoadContext) -> Result<TextAsset, AssetError> {
        let content = String::from_utf8(bytes.to_vec())
            .map_err(|e| AssetError::Deserialize(e.to_string()))?;
        Ok(TextAsset {
            content: format!("b:{content}"),
        })
    }
    fn extensions(&self) -> &[&str] {
        &["b"]
    }
}
