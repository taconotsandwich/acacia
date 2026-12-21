use acacia_loader::{AssetError, AssetLoader, LoadContext};

use crate::ZoneOverrideRegistry;
use crate::profile::ZoneProfile;

/// Loads baked `.acaciadata` documents whose type is
/// [`ZoneProfile::TYPE_NAME`](acacia_core::Asset::TYPE_NAME) into
/// [`ZoneProfile`]s.
///
/// The generic `.acaciadata` importer bakes the authored document into the
/// binary value format unchanged, so the loader reads the same document
/// `ZoneProfile::to_value` writes. Get one from
/// [`ZoneOverrideRegistry::loader`](crate::ZoneOverrideRegistry::loader).
pub(crate) struct ZoneProfileLoader {
    registry: ZoneOverrideRegistry,
}

impl ZoneProfileLoader {
    pub(crate) fn new(registry: ZoneOverrideRegistry) -> Self {
        Self { registry }
    }
}

impl AssetLoader for ZoneProfileLoader {
    type Asset = ZoneProfile;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<ZoneProfile, AssetError> {
        ZoneProfile::decode_bytes(bytes, &self.registry).map_err(|mut error| {
            error.profile = Some(ctx.asset_id);
            AssetError::Deserialize(error.to_string())
        })
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}
