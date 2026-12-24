use alloc::string::{String, ToString};
use alloc::vec::Vec;

use acacia_core::{Asset, AssetId, Resource};
#[cfg(feature = "std")]
use acacia_curve::{CurveKey, FloatCurve};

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
    #[cfg(feature = "std")]
    pub(crate) resident_footprint: crate::ResidentFootprint,
}

impl LoadContext {
    pub fn new(asset_id: AssetId) -> LoadContext {
        LoadContext {
            asset_id,
            extension: None,
            dependencies: Vec::new(),
            #[cfg(feature = "std")]
            resident_footprint: crate::ResidentFootprint::Unknown,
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

    /// Size of this decoded payload, excluding separately loaded dependencies.
    /// Unknown loaders are reported separately as serialized-size estimates.
    fn resident_footprint(&self, _asset: &Self::Asset) -> crate::ResidentFootprint {
        crate::ResidentFootprint::Unknown
    }
}

// ---------------------------------------------------------------------------
// ArtifactReader trait
// ---------------------------------------------------------------------------

/// The imported artifacts of code that decodes them itself, outside an
/// `AssetServer`, such as an editor world filling its handles straight from
/// the project's import store.
pub trait ArtifactReader {
    /// The bytes imported for `id`, or `None` when there are none to read.
    fn read(&self, id: AssetId) -> Option<Vec<u8>>;

    /// The bytes [`read`](Self::read) answered for `id` do not decode, for
    /// the reason in `message`.
    fn undecodable(&self, id: AssetId, message: String);
}

// ---------------------------------------------------------------------------
// Built-in byte/text assets
// ---------------------------------------------------------------------------

/// Raw asset bytes for files that do not have a more specific runtime loader.
#[derive(Clone, Debug, Default)]
pub struct Bytes {
    bytes: Vec<u8>,
}

impl Bytes {
    pub fn new(bytes: impl Into<Vec<u8>>) -> Self {
        Self { bytes: bytes.into() }
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn set_bytes(&mut self, bytes: impl Into<Vec<u8>>) {
        self.bytes = bytes.into();
    }

    pub fn with_bytes(mut self, bytes: impl Into<Vec<u8>>) -> Self {
        self.bytes = bytes.into();
        self
    }
}

impl Resource for Bytes {}
impl Asset for Bytes {
    const TYPE_NAME: &'static str = "acacia.loader.bytes";
}

pub struct BytesLoader;

impl AssetLoader for BytesLoader {
    type Asset = Bytes;

    fn resident_footprint(&self, asset: &Bytes) -> crate::ResidentFootprint {
        crate::ResidentFootprint::Measured((core::mem::size_of::<Bytes>() + asset.bytes.capacity()) as u64)
    }

    fn load(&self, bytes: &[u8], _ctx: &mut LoadContext) -> Result<Bytes, AssetError> {
        Ok(Bytes { bytes: bytes.to_vec() })
    }

    fn extensions(&self) -> &[&str] {
        &[]
    }
}

/// UTF-8 text asset for plain text configuration and data files.
#[derive(Clone, Debug, Default)]
pub struct Text {
    text: String,
}

impl Text {
    pub fn new(text: impl Into<String>) -> Self {
        Self { text: text.into() }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn set_text(&mut self, text: impl Into<String>) {
        self.text = text.into();
    }

    pub fn with_text(mut self, text: impl Into<String>) -> Self {
        self.text = text.into();
        self
    }
}

impl Resource for Text {}
impl Asset for Text {
    const TYPE_NAME: &'static str = "acacia.loader.text";
}

pub struct TextLoader;

impl AssetLoader for TextLoader {
    type Asset = Text;

    fn resident_footprint(&self, asset: &Text) -> crate::ResidentFootprint {
        crate::ResidentFootprint::Measured((core::mem::size_of::<Text>() + asset.text.capacity()) as u64)
    }

    fn load(&self, bytes: &[u8], _ctx: &mut LoadContext) -> Result<Text, AssetError> {
        let text = String::from_utf8(bytes.to_vec()).map_err(|err| AssetError::Deserialize(err.to_string()))?;
        Ok(Text { text })
    }

    fn extensions(&self) -> &[&str] {
        &["txt", "json", "toml", "yaml"]
    }
}

// ---------------------------------------------------------------------------
// Built-in float curve asset
// ---------------------------------------------------------------------------

/// Loads the baked `.acaciadata` documents whose type is
/// [`FloatCurve::TYPE_NAME`](acacia_core::Asset::TYPE_NAME) into [`FloatCurve`]s.
///
/// The generic `.acaciadata` importer bakes the authored document into the
/// binary value format unchanged, so the loader reads the authored document
/// through `acacia_curve::engine`. `AssetLoaderPlugin` registers it, which
/// needs `std`.
#[cfg(feature = "std")]
pub(crate) struct FloatCurveLoader;

#[cfg(feature = "std")]
impl AssetLoader for FloatCurveLoader {
    type Asset = FloatCurve;

    fn resident_footprint(&self, asset: &FloatCurve) -> crate::ResidentFootprint {
        let keys = asset.curve().len() * core::mem::size_of::<CurveKey<f32>>();
        crate::ResidentFootprint::Measured((core::mem::size_of::<FloatCurve>() + keys) as u64)
    }

    fn load(&self, bytes: &[u8], _ctx: &mut LoadContext) -> Result<FloatCurve, AssetError> {
        let document = acacia_binary::binary_value::decode(bytes).map_err(crate::engine::asset_error_from_binary)?;
        acacia_curve::engine::read_float_curve(document).map_err(|error| AssetError::Deserialize(error.to_string()))
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "tests/loader/mod.rs"]
mod tests;
