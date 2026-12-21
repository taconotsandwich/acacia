use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::{AssetRegistryError, ImportTarget, Sha256Digest, hash_bytes};

pub(super) const STORE_SCHEMA: u32 = 0;

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct HeadFile {
    pub(super) schema: u32,
    pub(super) generation_sha256: Sha256Digest,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct GenerationFile {
    pub(super) schema: u32,
    pub(super) registry_sha256: Sha256Digest,
    pub(super) manifests: Vec<GenerationManifest>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct GenerationManifest {
    pub(super) target_key: String,
    pub(super) target: ImportTarget,
    pub(super) manifest_sha256: Sha256Digest,
}

impl HeadFile {
    pub(super) fn new(generation_sha256: Sha256Digest) -> Self {
        Self {
            schema: STORE_SCHEMA,
            generation_sha256,
        }
    }

    pub(super) fn parse(source: &str, store_root: &Path) -> Result<Self, AssetRegistryError> {
        #[derive(Deserialize)]
        struct HeadSchema {
            schema: u32,
        }

        let version = toml::from_str::<HeadSchema>(source)
            .map_err(AssetRegistryError::from_toml_de)?
            .schema;
        if version != STORE_SCHEMA {
            return Err(AssetRegistryError::Import(format!(
                "project import store {} has unsupported schema version {version}, expected {STORE_SCHEMA}",
                store_root.display()
            )));
        }

        let head: Self = toml::from_str(source).map_err(AssetRegistryError::from_toml_de)?;
        if toml::to_string(&head).map_err(AssetRegistryError::from_toml_ser)? != source {
            return Err(AssetRegistryError::Import(
                "project import HEAD is not canonical".to_owned(),
            ));
        }
        Ok(head)
    }

    pub(super) fn canonical_bytes(&self) -> Result<Vec<u8>, AssetRegistryError> {
        Ok(toml::to_string(self)
            .map_err(AssetRegistryError::from_toml_ser)?
            .into_bytes())
    }
}

impl GenerationFile {
    pub(super) fn new(
        registry_sha256: Sha256Digest,
        mut manifests: Vec<GenerationManifest>,
    ) -> Result<Self, AssetRegistryError> {
        manifests.sort_by(|left, right| left.target_key.cmp(&right.target_key));
        validate_manifest_entries(&manifests)?;
        Ok(Self {
            schema: STORE_SCHEMA,
            registry_sha256,
            manifests,
        })
    }

    pub(super) fn parse(source: &str) -> Result<Self, AssetRegistryError> {
        let generation: Self = toml::from_str(source).map_err(AssetRegistryError::from_toml_de)?;
        check_schema("project import generation", generation.schema)?;
        validate_manifest_entries(&generation.manifests)?;
        if toml::to_string(&generation).map_err(AssetRegistryError::from_toml_ser)? != source {
            return Err(AssetRegistryError::Import(
                "project import generation descriptor is not canonical".to_owned(),
            ));
        }
        Ok(generation)
    }

    pub(super) fn canonical_bytes(&self) -> Result<Vec<u8>, AssetRegistryError> {
        Ok(toml::to_string(self)
            .map_err(AssetRegistryError::from_toml_ser)?
            .into_bytes())
    }

    pub(super) fn sha256(&self) -> Result<Sha256Digest, AssetRegistryError> {
        Ok(hash_bytes(&self.canonical_bytes()?))
    }
}

fn check_schema(kind: &'static str, schema: u32) -> Result<(), AssetRegistryError> {
    if schema != STORE_SCHEMA {
        return Err(AssetRegistryError::UnsupportedSchema {
            kind,
            version: schema,
            expected: STORE_SCHEMA,
        });
    }
    Ok(())
}

fn validate_manifest_entries(manifests: &[GenerationManifest]) -> Result<(), AssetRegistryError> {
    let mut previous_key: Option<&str> = None;
    for manifest in manifests {
        if manifest.target.cache_key() != manifest.target_key {
            return Err(AssetRegistryError::Import(format!(
                "generation target key '{}' does not match embedded target '{}'",
                manifest.target_key,
                manifest.target.cache_key()
            )));
        }
        if previous_key.is_some_and(|previous| previous >= manifest.target_key.as_str()) {
            return Err(AssetRegistryError::Import(
                "generation manifest entries must be sorted and unique".to_owned(),
            ));
        }
        previous_key = Some(&manifest.target_key);
    }
    Ok(())
}
