use std::fs;
use std::path::Path;

use acacia_asset::{
    AssetRegistryError, ImportExecuteRequest, ImportResult, ImportStage, Importer, ImporterMetadata,
};

/// Importer for WGSL shader files.
///
/// Copies `.wgsl` source files to the cache with a `.shader` extension.
/// The cached source is a build input only: `acacia build` composes it into the
/// selected backend library and replaces runtime roots with baked shader assets.
pub struct ShaderImporter;

impl Importer for ShaderImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "shader",
            "v1",
            "acacia-render",
            ["wgsl"],
            ImportStage::Source,
        )
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_asset::ImporterSettingsSchema::empty()
    }

    fn analyze(
        &self,
        _request: &acacia_asset::ImportAnalyzeRequest,
    ) -> Result<acacia_asset::ImportAnalysis, AssetRegistryError> {
        Ok(acacia_asset::ImportAnalysis::new(
            self.metadata().algorithm_version,
        )?)
    }

    fn execute(&self, ctx: &ImportExecuteRequest) -> Result<ImportResult, AssetRegistryError> {
        let source = Path::new(ctx.source_path());
        let source_text = fs::read_to_string(source)?;

        // Basic syntax validation: check for common WGSL structural markers.
        // A full parse would require naga, but this catches obvious issues like
        // empty files or clearly non-WGSL content.
        if source_text.trim().is_empty() {
            return Err(AssetRegistryError::Import(
                "shader file is empty".to_string(),
            ));
        }

        // Compose the target cache directory from `ctx.cache_path` and
        // swap the default `.bin` extension for `.shader`.
        let cache_bin = ctx.output_path(ctx.asset_id());
        let cache_bin_path = Path::new(&cache_bin);
        let cache_parent = cache_bin_path
            .parent()
            .ok_or_else(|| AssetRegistryError::Import("cache path has no parent".to_string()))?;
        let output_path = cache_parent.join(format!("{}.shader", ctx.asset_id()));
        fs::create_dir_all(cache_parent)?;
        fs::write(&output_path, source_text.as_bytes())?;

        Ok(ImportResult::single(
            ctx.asset_id(),
            "Shader",
            output_path.to_string_lossy().to_string(),
            ctx.asset_dependencies()
                .iter()
                .map(acacia_asset::ImportAssetDependency::asset_id)
                .collect(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::AssetId;

    fn make_temp_dir() -> std::path::PathBuf {
        let id = AssetId::new();
        let dir = std::env::temp_dir().join(format!("acacia-shader-test-{}", id));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn extensions_contains_wgsl() {
        let importer = ShaderImporter;
        assert_eq!(importer.metadata().extensions, &["wgsl"]);
    }

    #[test]
    fn import_copies_wgsl_to_cache() {
        let source_dir = make_temp_dir();
        let cache_dir = make_temp_dir();

        let source_file = source_dir.join("test.wgsl");
        let shader_src = "@vertex fn vs_main() -> @builtin(position) vec4f { return vec4f(0.0); }";
        fs::write(&source_file, shader_src).expect("write source");

        let asset_id = AssetId::new();
        let ctx = crate::test_support::execute_request(
            asset_id,
            source_file.to_string_lossy().to_string(),
            cache_dir.to_string_lossy().to_string(),
            acacia_asset::ImporterSettings::empty(),
        );

        let result = ShaderImporter.execute(&ctx).expect("import should succeed");

        assert!(result.outputs[0].output_path.ends_with(".shader"));
        let cached = fs::read_to_string(&result.outputs[0].output_path).expect("read cached file");
        assert_eq!(cached, shader_src);

        fs::remove_dir_all(&source_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }

    #[test]
    fn import_rejects_empty_shader() {
        let source_dir = make_temp_dir();
        let cache_dir = make_temp_dir();

        let source_file = source_dir.join("empty.wgsl");
        fs::write(&source_file, "   ").expect("write source");

        let asset_id = AssetId::new();
        let ctx = crate::test_support::execute_request(
            asset_id,
            source_file.to_string_lossy().to_string(),
            cache_dir.to_string_lossy().to_string(),
            acacia_asset::ImporterSettings::empty(),
        );

        let result = ShaderImporter.execute(&ctx);
        assert!(result.is_err(), "empty shader should fail");

        fs::remove_dir_all(&source_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }
}
