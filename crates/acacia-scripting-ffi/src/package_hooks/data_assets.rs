use std::fmt;

use acacia_ecs::World;

use crate::ffi::data_asset::envelope::BinaryTableError;

pub struct PreparedDataAsset(Box<dyn FnOnce(&mut World)>);

impl PreparedDataAsset {
    pub fn new(apply: impl FnOnce(&mut World) + 'static) -> Self {
        Self(Box::new(apply))
    }
}

/// Failure reported while preparing a package-owned data asset for application.
#[derive(Debug)]
pub enum DataAssetPrepareError {
    /// The binary data-asset envelope could not be decoded as a root table.
    BinaryEnvelope(BinaryTableError),
    /// Decoding or preparing the package-specific payload failed.
    Hook {
        context: &'static str,
        source: Box<dyn std::error::Error + Send + Sync>,
    },
}

impl From<BinaryTableError> for DataAssetPrepareError {
    fn from(error: BinaryTableError) -> Self {
        Self::BinaryEnvelope(error)
    }
}

impl fmt::Display for DataAssetPrepareError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BinaryEnvelope(error) => write!(f, "{error}"),
            Self::Hook { context, source } => write!(f, "{context}: {source}"),
        }
    }
}

impl std::error::Error for DataAssetPrepareError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::BinaryEnvelope(error) => Some(error),
            Self::Hook { source, .. } => Some(source.as_ref()),
        }
    }
}

pub type PrepareHook = fn(&World, &str, &str, &[u8]) -> Result<Option<PreparedDataAsset>, DataAssetPrepareError>;

static PREPARE: super::Registry<PrepareHook> = super::Registry::new();

pub fn register<Owner: 'static>(hook: PrepareHook) {
    PREPARE.register::<Owner>(hook);
}

pub(crate) fn prepare(
    world: &World,
    asset_id: &str,
    type_name: &str,
    payload: &[u8],
) -> Result<Vec<PreparedDataAsset>, DataAssetPrepareError> {
    PREPARE
        .callbacks()
        .into_iter()
        .map(|hook| hook(world, asset_id, type_name, payload))
        .filter_map(Result::transpose)
        .collect()
}

pub(crate) fn apply(world: &mut World, prepared: Vec<PreparedDataAsset>) {
    for value in prepared {
        (value.0)(world);
    }
}
