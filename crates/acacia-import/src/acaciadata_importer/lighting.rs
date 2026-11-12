use super::*;
use acacia_core::Asset;
use acacia_light3d::{LightmapData, ProbeVolumeData, ReflectionProbeData};

pub(super) fn import(
    request: &ImportExecuteRequest,
    type_name: &str,
    source: &str,
) -> Result<ImportResult, AssetRegistryError> {
    let invalid =
        |reason| AssetRegistryError::Import(format!("invalid lighting data source: {reason}"));
    let bytes = match type_name {
        ReflectionProbeData::TYPE_NAME => ReflectionProbeData::from_source(source)
            .map_err(invalid)?
            .encode(),
        ProbeVolumeData::TYPE_NAME => ProbeVolumeData::from_source(source)
            .map_err(invalid)?
            .encode(),
        LightmapData::TYPE_NAME => LightmapData::from_source(source).map_err(invalid)?.encode(),
        _ => return Err(invalid("unsupported lighting data type".to_owned())),
    }
    .map_err(|error| AssetRegistryError::Import(format!("{}: {error}", request.source_path())))?;
    typed::write_payload(request, type_name.to_owned(), &bytes)
}

#[cfg(test)]
#[path = "../tests/acaciadata_importer/lighting.rs"]
mod tests;
