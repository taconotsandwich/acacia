//! One `.acaciadata` source, read by the caller once and parsed here once.

use acacia_asset::{AssetRegistryError, acaciadata_type_header};
use serde::de::DeserializeOwned;
use toml::Spanned;
use toml::de::{DeTable, Deserializer};

pub(crate) struct AcaciaDataSource<'a> {
    path: &'a str,
    text: &'a str,
    document: Spanned<DeTable<'a>>,
}

impl<'a> AcaciaDataSource<'a> {
    pub(super) fn parse(path: &'a str, text: &'a str) -> Result<Self, AssetRegistryError> {
        Ok(Self {
            path,
            text,
            document: DeTable::parse(text)?,
        })
    }

    /// The source path, for the types that report errors against it.
    #[cfg(any(feature = "acacia-audio", feature = "acacia-animation3d"))]
    pub(super) fn path(&self) -> &'a str {
        self.path
    }

    /// The source text, for the types whose domain parsers read text.
    #[cfg(any(
        feature = "acacia-audio",
        feature = "acacia-graph",
        feature = "acacia-rendering3d",
        feature = "acacia-tilemap3d"
    ))]
    pub(crate) fn text(&self) -> &'a str {
        self.text
    }

    /// The envelope's top-level `type`.
    pub(super) fn type_name(&self) -> Result<String, AssetRegistryError> {
        acaciadata_type_header(self.document.get_ref()).map(str::to_owned)
    }

    /// Deserialize the parsed document as `T`. A failure reads exactly as
    /// `toml::from_str` on the source text would report it.
    pub(super) fn deserialize<T: DeserializeOwned>(self) -> Result<T, AssetRegistryError> {
        T::deserialize(Deserializer::from(self.document)).map_err(|mut error| {
            error.set_input(Some(self.text));
            AssetRegistryError::Import(format!("failed to parse '{}': {error}", self.path))
        })
    }
}
