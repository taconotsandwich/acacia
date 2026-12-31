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
        let content = String::from_utf8(bytes.to_vec()).map_err(|e| AssetError::Deserialize(e.to_string()))?;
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

/// The bytes the `.acaciadata` importer bakes from the authored `text`.
#[cfg(feature = "std")]
fn baked(text: &str) -> Vec<u8> {
    let value: acacia_binary::Value = toml::from_str(text).unwrap();
    acacia_binary::binary_value::encode(&value).unwrap()
}

#[cfg(feature = "std")]
const RAMP: &str = r#"
type = "acacia.curve.floatcurve"
schema = 0

[curve]
post_extrapolation = "Loop"
keys = [{ time = 0.0, value = 1.0 }, { time = 2.0, value = 5.0 }]
"#;

#[test]
#[cfg(feature = "std")]
fn float_curve_loader_reads_a_baked_document() {
    let loader = FloatCurveLoader;
    let asset = loader
        .load(&baked(RAMP), &mut LoadContext::new(AssetId::new()))
        .unwrap();
    assert_eq!(asset.curve().sample(1.0), 3.0);
    assert_eq!(asset.curve().sample(3.0), 3.0, "the curve repeats past its last key");
    assert_eq!(loader.extensions(), &["acaciadata"]);
    let held = core::mem::size_of::<FloatCurve>() + 2 * core::mem::size_of::<CurveKey<f32>>();
    assert_eq!(
        loader.resident_footprint(&asset),
        crate::ResidentFootprint::Measured(held as u64)
    );
}

#[test]
#[cfg(feature = "std")]
fn float_curve_loader_refuses_what_is_not_a_float_curve() {
    let loader = FloatCurveLoader;
    let mut ctx = LoadContext::new(AssetId::new());
    assert!(matches!(
        loader.load(b"not a binary value", &mut ctx),
        Err(AssetError::Deserialize(_))
    ));
    match loader.load(&baked(&RAMP.replace("schema = 0", "schema = 1")), &mut ctx) {
        Err(AssetError::Deserialize(message)) => assert!(message.contains("schema 1"), "{message}"),
        other => panic!("a later schema loaded: {other:?}"),
    }
}
