use alloc::vec;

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
