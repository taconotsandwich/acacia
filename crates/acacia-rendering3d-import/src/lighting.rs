//! The baked lighting data types of `.acaciadata`, which bake to the validated
//! payloads of the 3D rendering package.

use std::sync::Arc;

use acacia_asset::{AssetRegistryError, ImportExecuteRequest, ImportResult};
use acacia_core::Asset;
use acacia_light3d::{LightmapData, ProbeVolumeData, ReflectionProbeData};

use acacia_import_core::source::AcaciaDataSource;
use acacia_import_core::typed_data::TypedDataImporter;

const LIGHTING_DATA_TYPE_NAMES: [&str; 3] = [
    "acacia.light3d.reflectionprobedata",
    "acacia.light3d.probevolumedata",
    "acacia.light3d.lightmapdata",
];

pub(crate) fn lighting_data() -> [Arc<dyn TypedDataImporter>; 3] {
    LIGHTING_DATA_TYPE_NAMES
        .map(|type_name| -> Arc<dyn TypedDataImporter> { Arc::new(LightingDataImporter { type_name }) })
}

struct LightingDataImporter {
    type_name: &'static str,
}

impl TypedDataImporter for LightingDataImporter {
    fn type_name(&self) -> &'static str {
        self.type_name
    }

    fn execute(
        &self,
        request: &ImportExecuteRequest,
        source: AcaciaDataSource<'_>,
    ) -> Result<ImportResult, AssetRegistryError> {
        import(request, self.type_name, source.text())
    }
}

fn import(request: &ImportExecuteRequest, type_name: &str, source: &str) -> Result<ImportResult, AssetRegistryError> {
    let invalid = |reason: acacia_light3d::LightingDataSourceError| {
        AssetRegistryError::Import(format!("invalid lighting data source: {reason}"))
    };
    let bytes = match type_name {
        ReflectionProbeData::TYPE_NAME => ReflectionProbeData::from_source(source).map_err(invalid)?.encode(),
        ProbeVolumeData::TYPE_NAME => ProbeVolumeData::from_source(source).map_err(invalid)?.encode(),
        LightmapData::TYPE_NAME => LightmapData::from_source(source).map_err(invalid)?.encode(),
        _ => {
            return Err(AssetRegistryError::Import(
                "invalid lighting data source: unsupported lighting data type".to_owned(),
            ));
        }
    }
    .map_err(|error| AssetRegistryError::Import(format!("{}: {error}", request.source_path())))?;
    acacia_import_core::typed::write_payload(request, type_name.to_owned(), &bytes)
}

#[cfg(test)]
#[path = "tests/lighting/mod.rs"]
mod tests;
