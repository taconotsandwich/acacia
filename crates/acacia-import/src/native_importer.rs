use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use acacia_asset::{
    hash_file, AssetRegistryError, ImportAnalysis, ImportContext, ImportOutput, ImportResult,
    ImportStage, Importer, ImporterMetadata, ImporterSettings, ImporterSettingsSchema,
    TextureFormatOverride,
};
use acacia_dylib::{
    decode_native_importer_message, encode_native_importer_message, DylibError,
    LoadedNativeImporter, NativeAnalyzeRequest, NativeAnalyzeResult, NativeFingerprintRequest,
    NativeFingerprintResult, NativeImportOutput, NativeImportProfile, NativeImportRequest,
    NativeImportResult, NativeImporterStage, NativeTextureFormat,
};
use serde::de::DeserializeOwned;
use serde::Serialize;

/// Bridges one validated native importer into Acacia's importer catalog.
#[derive(Debug, Clone)]
pub struct NativeImporterAdapter {
    importer: LoadedNativeImporter,
    metadata: ImporterMetadata,
}

impl NativeImporterAdapter {
    pub fn new(importer: LoadedNativeImporter) -> Self {
        let stage = match importer.stage() {
            NativeImporterStage::Source => ImportStage::Source,
            NativeImporterStage::Aggregate => ImportStage::Aggregate,
        };
        let metadata = ImporterMetadata::new(
            importer.id(),
            importer.algorithm_version(),
            importer.package(),
            importer.extensions(),
            stage,
        );
        Self { importer, metadata }
    }

    fn invoke<Request, Response>(
        &self,
        operation: &'static str,
        request: &Request,
        callback: fn(&LoadedNativeImporter, &[u8]) -> Result<Vec<u8>, DylibError>,
    ) -> Result<Response, AssetRegistryError>
    where
        Request: Serialize,
        Response: DeserializeOwned,
    {
        let request = encode_native_importer_message(request)
            .map_err(|error| self.error(operation, format!("failed to encode request: {error}")))?;
        let response = callback(&self.importer, &request)
            .map_err(|error| self.error(operation, error.to_string()))?;
        decode_native_importer_message(&response)
            .map_err(|error| self.error(operation, format!("returned invalid JSON: {error}")))
    }

    fn error(&self, operation: &str, message: impl AsRef<str>) -> AssetRegistryError {
        AssetRegistryError::Import(format!(
            "native importer '{}' from plugin '{}' failed to {operation}: {}",
            self.metadata.id,
            self.importer.library_name(),
            message.as_ref()
        ))
    }

    fn import_request(
        &self,
        ctx: &ImportContext,
    ) -> Result<NativeImportRequest, AssetRegistryError> {
        let fingerprint_inputs = ctx
            .fingerprint_inputs
            .iter()
            .enumerate()
            .map(|(index, path)| {
                path_to_wire(path, || {
                    self.error(
                        "import",
                        format!("fingerprint input {index} is not valid UTF-8"),
                    )
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let asset_ids_by_path = ctx
            .asset_ids_by_path
            .iter()
            .map(|(path, asset_id)| (path.clone(), asset_id.to_string()))
            .collect::<BTreeMap<_, _>>();

        Ok(NativeImportRequest {
            asset_id: ctx.asset_id.to_string(),
            source_path: ctx.source_path.clone(),
            cache_dir: ctx.cache_dir.clone(),
            dependencies: ctx.dependencies.iter().map(ToString::to_string).collect(),
            asset_dir: ctx.asset_dir.clone(),
            source_relative_path: ctx.source_relative_path.clone(),
            asset_ids_by_path,
            fingerprint_inputs,
            settings: ctx.settings.clone(),
            active_profile: NativeImportProfile {
                name: ctx.target.cache_key(),
                texture_format: texture_format_to_wire(ctx.target.texture_format()),
                max_texture_size: ctx.target.max_texture_size(),
            },
        })
    }

    fn convert_import_result(
        &self,
        ctx: &ImportContext,
        result: NativeImportResult,
    ) -> Result<(ImportResult, Vec<PathBuf>), AssetRegistryError> {
        let mut outputs = Vec::with_capacity(result.outputs.len());
        for (output_index, output) in result.outputs.into_iter().enumerate() {
            outputs.push(self.convert_output(ctx, output_index, output)?);
        }
        let fingerprint_inputs = result
            .fingerprint_inputs
            .into_iter()
            .map(PathBuf::from)
            .collect();
        Ok((ImportResult { outputs }, fingerprint_inputs))
    }

    fn convert_output(
        &self,
        ctx: &ImportContext,
        output_index: usize,
        output: NativeImportOutput,
    ) -> Result<ImportOutput, AssetRegistryError> {
        let dependencies = output
            .dependencies
            .iter()
            .enumerate()
            .map(|(dependency_index, reference)| {
                ctx.resolve_asset_reference(reference).ok_or_else(|| {
                    self.error(
                        "import",
                        format!(
                            "output {output_index} dependency {dependency_index} has unknown asset reference '{reference}'"
                        ),
                    )
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let asset_id = output
            .subasset
            .as_deref()
            .map_or(ctx.asset_id, |fragment| ctx.subasset_id(fragment));
        let output_hash = hash_file(Path::new(&output.output_path)).map_err(|error| {
            self.error(
                "import",
                format!(
                    "could not hash output {output_index} '{}': {error}",
                    output.output_path
                ),
            )
        })?;

        Ok(ImportOutput {
            asset_id,
            subasset: output.subasset,
            type_name: output.type_name,
            output_path: output.output_path,
            output_hash,
            dependencies,
        })
    }
}

impl Importer for NativeImporterAdapter {
    fn metadata(&self) -> ImporterMetadata {
        self.metadata.clone()
    }

    fn settings_schema(&self) -> ImporterSettingsSchema {
        ImporterSettingsSchema::empty()
    }

    fn analyze(
        &self,
        source: &Path,
        asset_dir: &Path,
        settings: &ImporterSettings,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        let request = NativeAnalyzeRequest {
            source: path_to_wire(source, || {
                self.error("analyze", "source path is not valid UTF-8")
            })?,
            asset_dir: path_to_wire(asset_dir, || {
                self.error("analyze", "asset directory is not valid UTF-8")
            })?,
            settings: settings.clone(),
        };
        let result: NativeAnalyzeResult =
            self.invoke("analyze", &request, LoadedNativeImporter::invoke_analyze)?;
        Ok(ImportAnalysis {
            fingerprint_inputs: result
                .fingerprint_inputs
                .into_iter()
                .map(PathBuf::from)
                .collect(),
            claimed_sources: result
                .claimed_sources
                .into_iter()
                .map(PathBuf::from)
                .collect(),
        })
    }

    fn fingerprint_salt(&self, source: &Path) -> Result<String, AssetRegistryError> {
        let request = NativeFingerprintRequest {
            source: path_to_wire(source, || {
                self.error("compute fingerprint salt", "source path is not valid UTF-8")
            })?,
        };
        let result: NativeFingerprintResult = self.invoke(
            "compute fingerprint salt",
            &request,
            LoadedNativeImporter::invoke_fingerprint_salt,
        )?;
        Ok(result.salt)
    }

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        let request = self.import_request(ctx)?;
        let result: NativeImportResult =
            self.invoke("import", &request, LoadedNativeImporter::invoke_import)?;
        let (result, fingerprint_inputs) = self.convert_import_result(ctx, result)?;
        ctx.fingerprint_inputs.clear();
        for path in fingerprint_inputs {
            ctx.add_fingerprint_input(path);
        }
        Ok(result)
    }
}

fn path_to_wire(
    path: &Path,
    error: impl FnOnce() -> AssetRegistryError,
) -> Result<String, AssetRegistryError> {
    path.to_str().map(str::to_owned).ok_or_else(error)
}

fn texture_format_to_wire(format: TextureFormatOverride) -> NativeTextureFormat {
    match format {
        TextureFormatOverride::Original => NativeTextureFormat::Original,
        TextureFormatOverride::Bc => NativeTextureFormat::Bc,
        TextureFormatOverride::Astc => NativeTextureFormat::Astc,
        TextureFormatOverride::Etc2 => NativeTextureFormat::Etc2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_texture_format_maps_to_the_wire_contract() {
        assert_eq!(
            texture_format_to_wire(TextureFormatOverride::Original),
            NativeTextureFormat::Original
        );
        assert_eq!(
            texture_format_to_wire(TextureFormatOverride::Bc),
            NativeTextureFormat::Bc
        );
        assert_eq!(
            texture_format_to_wire(TextureFormatOverride::Astc),
            NativeTextureFormat::Astc
        );
        assert_eq!(
            texture_format_to_wire(TextureFormatOverride::Etc2),
            NativeTextureFormat::Etc2
        );
    }

    #[cfg(unix)]
    #[test]
    fn non_utf8_paths_are_rejected_before_crossing_the_wire() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let path = Path::new(OsStr::from_bytes(b"asset-\xff.bin"));
        let error = path_to_wire(path, || {
            AssetRegistryError::Import("path is not UTF-8".to_owned())
        })
        .expect_err("non-UTF-8 path must be rejected");
        assert_eq!(error.to_string(), "import error: path is not UTF-8");
    }
}
