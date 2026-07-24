use serde::{Deserialize, Serialize};

use crate::{hash_bytes, AssetRegistryError, ImportTarget};

pub(super) const STORE_SCHEMA: u32 = 1;

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct HeadFile {
    pub(super) schema: u32,
    pub(super) generation_sha256: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct GenerationFile {
    pub(super) schema: u32,
    pub(super) registry_sha256: String,
    pub(super) manifests: Vec<GenerationManifest>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct GenerationManifest {
    pub(super) target_key: String,
    pub(super) target: ImportTarget,
    pub(super) manifest_sha256: String,
}

impl HeadFile {
    pub(super) fn new(generation_sha256: String) -> Self {
        Self {
            schema: STORE_SCHEMA,
            generation_sha256,
        }
    }

    pub(super) fn parse(source: &str) -> Result<Self, AssetRegistryError> {
        let head: Self = toml::from_str(source)?;
        check_schema("project import HEAD", head.schema)?;
        validate_sha256("HEAD generation", &head.generation_sha256)?;
        if toml::to_string(&head)? != source {
            return Err(AssetRegistryError::Import(
                "project import HEAD is not canonical".to_owned(),
            ));
        }
        Ok(head)
    }

    pub(super) fn canonical_bytes(&self) -> Result<Vec<u8>, AssetRegistryError> {
        Ok(toml::to_string(self)?.into_bytes())
    }
}

impl GenerationFile {
    pub(super) fn new(
        registry_sha256: String,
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
        let generation: Self = toml::from_str(source)?;
        check_schema("project import generation", generation.schema)?;
        validate_sha256("generation registry", &generation.registry_sha256)?;
        validate_manifest_entries(&generation.manifests)?;
        if toml::to_string(&generation)? != source {
            return Err(AssetRegistryError::Import(
                "project import generation descriptor is not canonical".to_owned(),
            ));
        }
        Ok(generation)
    }

    pub(super) fn canonical_bytes(&self) -> Result<Vec<u8>, AssetRegistryError> {
        Ok(toml::to_string(self)?.into_bytes())
    }

    pub(super) fn sha256(&self) -> Result<String, AssetRegistryError> {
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
        validate_sha256("generation manifest", &manifest.manifest_sha256)?;
        if previous_key.is_some_and(|previous| previous >= manifest.target_key.as_str()) {
            return Err(AssetRegistryError::Import(
                "generation manifest entries must be sorted and unique".to_owned(),
            ));
        }
        previous_key = Some(&manifest.target_key);
    }
    Ok(())
}

pub(super) fn validate_sha256(name: &str, value: &str) -> Result<(), AssetRegistryError> {
    if value.len() != 64
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err(AssetRegistryError::Import(format!(
            "{name} SHA-256 digest '{value}' is not canonical"
        )));
    }
    Ok(())
}
