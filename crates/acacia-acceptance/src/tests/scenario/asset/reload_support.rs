use acacia_loader::catalog::TOML_CATALOG_SCHEMA as FIXTURE_CATALOG_SCHEMA;

use std::collections::BTreeSet;

use acacia_core::{Asset, AssetId, Resource};
use acacia_loader::{AssetError, AssetLoader, LoadContext, Text, TomlCatalog};

use crate::{ClockControl, RandomnessControl, ScenarioAdapter};

use super::super::*;

const RELOAD_ID: &str = "02000000-0000-4000-8000-000000000001";
pub(super) const REVIEWED_REJECTION: &str = "reviewed reload rejection";
pub(super) const INCOMPATIBLE_ASSET_TYPE: &str = "IncompatibleAsset";

pub(super) fn asset_scope() -> (ScenarioScope, std::path::PathBuf) {
    let metadata = metadata_with(
        BTreeSet::from([ScenarioAdapter::AssetServer]),
        ClockControl::None,
        RandomnessControl::None,
    );
    let (mut scope, _) = installed_scope_with_metadata("falling_body", metadata);
    let root = install_planned_workspace(&mut scope);
    (scope, root)
}

pub(super) fn reload_id() -> AssetId {
    RELOAD_ID.parse().unwrap()
}

pub(super) fn reload_catalog(id: AssetId, key: &str, type_name: &str) -> TomlCatalog {
    TomlCatalog::from_toml(&format!(
        r#"
schema = {FIXTURE_CATALOG_SCHEMA}

[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{id}"
type_name = "{type_name}"
content_group = 1
offset = 0
compressed_size = 3
uncompressed_size = 3
keys = ["project://assets/{key}"]
"#
    ))
    .unwrap()
}

pub(super) struct PrefixLoader {
    prefix: &'static str,
    extension: &'static str,
    reject: bool,
}

pub(super) struct IncompatibleAsset;

impl Resource for IncompatibleAsset {}
impl Asset for IncompatibleAsset {
    const TYPE_NAME: &'static str = "IncompatibleAsset";
}

pub(super) struct IncompatibleLoader;

impl AssetLoader for IncompatibleLoader {
    type Asset = IncompatibleAsset;

    fn load(&self, _: &[u8], _: &mut LoadContext) -> Result<Self::Asset, AssetError> {
        Ok(IncompatibleAsset)
    }

    fn extensions(&self) -> &[&str] {
        &["incompatible"]
    }
}

impl PrefixLoader {
    pub(super) const fn a() -> Self {
        Self {
            prefix: "a",
            extension: "a",
            reject: false,
        }
    }

    pub(super) const fn b() -> Self {
        Self {
            prefix: "b",
            extension: "b",
            reject: false,
        }
    }

    pub(super) const fn rejecting_b() -> Self {
        Self {
            prefix: "b",
            extension: "b",
            reject: true,
        }
    }
}

impl AssetLoader for PrefixLoader {
    type Asset = Text;

    fn load(&self, bytes: &[u8], _: &mut LoadContext) -> Result<Text, AssetError> {
        if self.reject && bytes == b"reject" {
            return Err(AssetError::Deserialize(REVIEWED_REJECTION.to_owned()));
        }
        let content = std::str::from_utf8(bytes).map_err(|error| AssetError::Deserialize(error.to_string()))?;
        Ok(Text {
            text: format!("{}:{content}", self.prefix),
        })
    }

    fn extensions(&self) -> &[&str] {
        std::slice::from_ref(&self.extension)
    }
}
