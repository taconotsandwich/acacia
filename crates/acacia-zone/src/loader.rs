use acacia_loader::{AssetError, AssetLoader, LoadContext};

use crate::profile::ZoneProfile;
use crate::registry::OverrideDecoders;

/// Loads baked `.acaciadata` documents whose type is
/// [`ZoneProfile::TYPE_NAME`](acacia_core::Asset::TYPE_NAME) into
/// [`ZoneProfile`]s.
///
/// The generic `.acaciadata` importer bakes the authored document into the
/// binary value format unchanged, so the loader reads the same document
/// `ZoneProfile::to_value` writes. Get one from
/// [`ZoneOverrideRegistry::loader`](crate::ZoneOverrideRegistry::loader).
pub struct ZoneProfileLoader {
    decoders: OverrideDecoders,
}

impl ZoneProfileLoader {
    pub(crate) fn new(decoders: OverrideDecoders) -> Self {
        Self { decoders }
    }
}

impl AssetLoader for ZoneProfileLoader {
    type Asset = ZoneProfile;

    fn load(&self, bytes: &[u8], _ctx: &mut LoadContext) -> Result<ZoneProfile, AssetError> {
        let value = acacia_binary::binary_value::decode(bytes)
            .map_err(|error| AssetError::Deserialize(error.to_string()))?;
        ZoneProfile::from_value(&value, &self.decoders)
            .map_err(|error| AssetError::Deserialize(error.to_string()))
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}
