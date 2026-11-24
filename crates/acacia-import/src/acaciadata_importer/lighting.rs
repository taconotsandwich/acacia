//! The baked lighting data types of `.acaciadata`, which bake to the validated
//! payloads of the 3D rendering package.

use std::sync::Arc;

#[cfg(feature = "acacia-rendering3d")]
use acacia_asset::{AssetRegistryError, ImportExecuteRequest, ImportResult};
#[cfg(feature = "acacia-rendering3d")]
use acacia_core::Asset;
#[cfg(feature = "acacia-rendering3d")]
use acacia_light3d::{LightmapData, ProbeVolumeData, ReflectionProbeData};

#[cfg(feature = "acacia-rendering3d")]
use acacia_import_core::source::AcaciaDataSource;
use acacia_import_core::typed_data::{TypedDataImporter, UnavailableTypedData};

const LIGHTING_DATA_TYPE_NAMES: [&str; 3] = [
    "acacia.light3d.reflectionprobedata",
    "acacia.light3d.probevolumedata",
    "acacia.light3d.lightmapdata",
];

/// The importers of baked lighting data, when the project enables their
/// package.
pub(super) fn lighting_data(enabled: bool) -> [Arc<dyn TypedDataImporter>; 3] {
    LIGHTING_DATA_TYPE_NAMES.map(|type_name| -> Arc<dyn TypedDataImporter> {
        #[cfg(feature = "acacia-rendering3d")]
        if enabled {
            return Arc::new(LightingDataImporter { type_name });
        }
        #[cfg(not(feature = "acacia-rendering3d"))]
        let _ = enabled;
        Arc::new(UnavailableTypedData {
            type_name,
            package: "acacia-rendering3d",
        })
    })
}

#[cfg(feature = "acacia-rendering3d")]
struct LightingDataImporter {
    type_name: &'static str,
}

#[cfg(feature = "acacia-rendering3d")]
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

#[cfg(feature = "acacia-rendering3d")]
fn import(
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
    acacia_import_core::typed::write_payload(request, type_name.to_owned(), &bytes)
}

#[cfg(all(test, feature = "acacia-rendering3d"))]
#[path = "../tests/acaciadata_importer/lighting.rs"]
mod tests;
