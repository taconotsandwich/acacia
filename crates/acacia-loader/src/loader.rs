use acacia_core::{Asset, AssetId, Resource};

use crate::error::AssetError;

// ---------------------------------------------------------------------------
// LoadContext
// ---------------------------------------------------------------------------

/// Context provided to loaders during asset loading.
pub struct LoadContext {
    /// The ID of the asset being loaded.
    pub asset_id: AssetId,
    /// The file extension hint (if available from the catalog key).
    pub extension: Option<String>,
    /// Dependencies discovered during loading (populated by the loader).
    pub dependencies: Vec<AssetId>,
}

impl LoadContext {
    pub fn new(asset_id: AssetId) -> LoadContext {
        LoadContext {
            asset_id,
            extension: None,
            dependencies: Vec::new(),
        }
    }

    /// Record a dependency on another asset.
    pub fn add_dependency(&mut self, id: AssetId) {
        self.dependencies.push(id);
    }
}

// ---------------------------------------------------------------------------
// AssetLoader trait
// ---------------------------------------------------------------------------

/// Transforms raw bytes into a typed asset `T`.
pub trait AssetLoader: Send + Sync + 'static {
    type Asset: Asset;

    /// Load an asset from raw bytes.
    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<Self::Asset, AssetError>;

    /// File extensions this loader handles (e.g., &["png", "jpg"]).
    fn extensions(&self) -> &[&str];
}

// ---------------------------------------------------------------------------
// Built-in byte/text assets
// ---------------------------------------------------------------------------

/// Raw asset bytes for files that do not have a more specific runtime loader.
#[derive(Clone, Debug)]
pub struct Bytes {
    pub bytes: Vec<u8>,
}

impl Resource for Bytes {}
impl Asset for Bytes {
    const TYPE_NAME: &'static str = "acacia.loader.bytes";
}

pub struct BytesLoader;

impl AssetLoader for BytesLoader {
    type Asset = Bytes;

    fn load(&self, bytes: &[u8], _ctx: &mut LoadContext) -> Result<Bytes, AssetError> {
        Ok(Bytes {
            bytes: bytes.to_vec(),
        })
    }

    fn extensions(&self) -> &[&str] {
        &[]
    }
}

/// UTF-8 text asset for plain text configuration and data files.
#[derive(Clone, Debug)]
pub struct Text {
    pub text: String,
}

impl Resource for Text {}
impl Asset for Text {
    const TYPE_NAME: &'static str = "acacia.loader.text";
}

pub struct TextLoader;

impl AssetLoader for TextLoader {
    type Asset = Text;

    fn load(&self, bytes: &[u8], _ctx: &mut LoadContext) -> Result<Text, AssetError> {
        let text = String::from_utf8(bytes.to_vec())
            .map_err(|err| AssetError::Deserialize(err.to_string()))?;
        Ok(Text { text })
    }

    fn extensions(&self) -> &[&str] {
        &["txt", "json", "toml", "yaml"]
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::Resource;

    struct TextAsset {
        content: String,
    }
    impl Resource for TextAsset {}
    impl Asset for TextAsset {
        const TYPE_NAME: &'static str = "TextAsset";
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

    #[test]
    fn text_loader_loads_valid_utf8() {
        let loader = TextLoader;
        let mut ctx = LoadContext::new(AssetId::new());
        let result = loader.load(b"hello world", &mut ctx);
        let asset = result.expect("should load");
        assert_eq!(asset.content, "hello world");
    }

    #[test]
    fn text_loader_rejects_invalid_utf8() {
        let loader = TextLoader;
        let mut ctx = LoadContext::new(AssetId::new());
        let result = loader.load(&[0xFF, 0xFE], &mut ctx);
        assert!(result.is_err());
    }

    #[test]
    fn built_in_binary_loader_preserves_bytes() {
        let loader = BytesLoader;
        let mut ctx = LoadContext::new(AssetId::new());
        let asset = loader.load(&[1, 2, 3], &mut ctx).unwrap();
        assert_eq!(asset.bytes, vec![1, 2, 3]);
    }

    #[test]
    fn built_in_text_loader_loads_utf8() {
        // `super::` because this module declares its own `TextLoader` double.
        let loader = super::TextLoader;
        let mut ctx = LoadContext::new(AssetId::new());
        let asset = loader.load(b"hello", &mut ctx).unwrap();
        assert_eq!(asset.text, "hello");
    }

    #[test]
    fn text_loader_extensions() {
        let loader = TextLoader;
        assert_eq!(loader.extensions(), &["txt"]);
    }

    #[test]
    fn load_context_dependencies() {
        let mut ctx = LoadContext::new(AssetId::new());
        let dep = AssetId::new();
        ctx.add_dependency(dep);
        assert_eq!(ctx.dependencies.len(), 1);
        assert_eq!(ctx.dependencies[0], dep);
    }

    #[test]
    fn load_context_extension_hint() {
        let mut ctx = LoadContext::new(AssetId::new());
        assert!(ctx.extension.is_none());
        ctx.extension = Some("png".to_string());
        assert_eq!(ctx.extension.as_deref(), Some("png"));
    }

    #[test]
    fn asset_loader_is_object_safe_via_associated_type() {
        fn accepts_loader<L: AssetLoader>(_loader: &L) {}
        let loader = TextLoader;
        accepts_loader(&loader);
    }
}
