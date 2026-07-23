use super::*;
use acacia_asset::{
    project_import_cache_dir, AssetRegistryError, ImportAnalysis, ImportContext, ImportResult,
    ImportStage, Importer, ImporterMetadata,
};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

fn make_temp_dir() -> PathBuf {
    let id = acacia_core::AssetId::new();
    let dir = std::env::temp_dir()
        .join(format!("acacia-test-{}", id))
        .join("assets");
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn default_target_cache_key() -> String {
    acacia_asset::ImportTarget::default().cache_key()
}

macro_rules! empty_settings_schema {
    () => {
        fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
            acacia_asset::ImporterSettingsSchema::empty()
        }
    };
}

struct MultiOutputImporter;

impl Importer for MultiOutputImporter {
    fn metadata(&self) -> ImporterMetadata {
        test_importer_metadata("test-multi-output", &["multi"])
    }

    empty_settings_schema!();

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        let primary_bytes = b"primary mesh bytes";
        let primary_path = ctx.cache_path(ctx.asset_id);
        // Ensure parent dir exists for subasset writes through ctx.cache_path.
        if let Some(parent) = Path::new(&primary_path).parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&primary_path, primary_bytes)?;

        let fragment = "material/0.acaciadata";
        let material_id = ctx.subasset_id(fragment);
        let material_bytes = b"type = \"acacia.material.unlit\"\nbase_color = [1.0, 1.0, 1.0, 1.0]";
        let material_path = ctx.cache_path(material_id);
        fs::write(&material_path, material_bytes)?;

        Ok(ImportResult {
            outputs: vec![
                acacia_asset::ImportOutput {
                    asset_id: ctx.asset_id,
                    subasset: None,
                    type_name: "Mesh".to_string(),
                    output_path: primary_path,
                    output_hash: acacia_asset::hash_bytes(primary_bytes),
                    dependencies: Vec::new(),
                },
                acacia_asset::ImportOutput {
                    asset_id: material_id,
                    subasset: Some(fragment.to_string()),
                    type_name: "Material".to_string(),
                    output_path: material_path,
                    output_hash: acacia_asset::hash_bytes(material_bytes),
                    dependencies: vec![ctx.asset_id],
                },
            ],
        })
    }
}

struct ShrinkingOutputImporter;

impl Importer for ShrinkingOutputImporter {
    fn metadata(&self) -> ImporterMetadata {
        test_importer_metadata("test-shrinking-output", &["shrink"])
    }

    empty_settings_schema!();

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        let mode = fs::read_to_string(&ctx.source_path)?;
        let primary_bytes = mode.as_bytes();
        let primary_path = ctx.cache_path(ctx.asset_id);
        if let Some(parent) = Path::new(&primary_path).parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&primary_path, primary_bytes)?;

        let mut outputs = vec![acacia_asset::ImportOutput {
            asset_id: ctx.asset_id,
            subasset: None,
            type_name: "Parent".to_string(),
            output_path: primary_path.clone(),
            output_hash: acacia_asset::hash_bytes(primary_bytes),
            dependencies: Vec::new(),
        }];

        if mode == "with-child" {
            let fragment = "child/0.tex";
            let child_id = ctx.subasset_id(fragment);
            let child_path = PathBuf::from(ctx.cache_path(child_id)).with_extension("tex");
            fs::write(&child_path, b"child")?;
            outputs.push(acacia_asset::ImportOutput {
                asset_id: child_id,
                subasset: Some(fragment.to_string()),
                type_name: "Texture".to_string(),
                output_path: child_path.to_string_lossy().to_string(),
                output_hash: acacia_asset::hash_bytes(b"child"),
                dependencies: vec![ctx.asset_id],
            });
        } else if mode == "invalid" {
            let fragment = "broken/0.tex";
            let broken_id = ctx.subasset_id(fragment);
            let missing_path = PathBuf::from(ctx.cache_path(broken_id)).with_extension("tex");
            outputs.push(acacia_asset::ImportOutput {
                asset_id: broken_id,
                subasset: Some(fragment.to_string()),
                type_name: "Texture".to_string(),
                output_path: missing_path.to_string_lossy().to_string(),
                output_hash: acacia_asset::hash_bytes(b"missing"),
                dependencies: vec![ctx.asset_id],
            });
        }

        Ok(ImportResult { outputs })
    }
}

struct StubTextureImporter;

impl Importer for StubTextureImporter {
    fn metadata(&self) -> ImporterMetadata {
        test_importer_metadata("test-stub-texture", &["png"])
    }

    empty_settings_schema!();

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        let bytes = b"texture bytes";
        let output_path = ctx.cache_path(ctx.asset_id);
        if let Some(parent) = Path::new(&output_path).parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&output_path, bytes)?;
        Ok(ImportResult::single(
            ctx.asset_id,
            "Texture",
            output_path,
            acacia_asset::hash_bytes(bytes),
            Vec::new(),
        ))
    }
}

struct ConflictingTextImporter;

impl Importer for ConflictingTextImporter {
    fn metadata(&self) -> ImporterMetadata {
        test_importer_metadata("conflicting-text", &["TXT"])
    }

    empty_settings_schema!();

    fn import(&self, _ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        panic!("registration collision test never executes this importer")
    }
}

struct PathDependentImporter;

impl Importer for PathDependentImporter {
    fn metadata(&self) -> ImporterMetadata {
        test_importer_metadata("test-path-dependent", &["dep"])
    }

    empty_settings_schema!();

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        let dependency = ctx
            .resolve_asset_reference("project://assets/textures/albedo.png")
            .ok_or_else(|| {
                AssetRegistryError::Import("expected texture path to resolve".to_string())
            })?;
        let bytes = b"dependent bytes";
        let output_path = ctx.cache_path(ctx.asset_id);
        if let Some(parent) = Path::new(&output_path).parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&output_path, bytes)?;
        Ok(ImportResult::single(
            ctx.asset_id,
            "DependentAsset",
            output_path,
            acacia_asset::hash_bytes(bytes),
            vec![dependency],
        ))
    }
}

/// Importer that declares one sibling file through analysis and
/// records it in `ImportContext.fingerprint_inputs`. Used to verify the
/// composite-fingerprint logic.
struct SidecarAwareImporter;

impl Importer for SidecarAwareImporter {
    fn metadata(&self) -> ImporterMetadata {
        test_importer_metadata("test-sidecar-aware", &["sidecared"])
    }

    empty_settings_schema!();

    fn analyze(
        &self,
        source: &Path,
        _asset_dir: &Path,
        _settings: &acacia_asset::ImporterSettings,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        let sidecar = source.with_extension("sidecared.sidecar");
        Ok(ImportAnalysis {
            fingerprint_inputs: vec![sidecar.clone()],
            claimed_sources: vec![sidecar],
        })
    }

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        let bytes = std::fs::read(&ctx.source_path)?;
        let output_path = ctx.cache_path(ctx.asset_id);
        if let Some(parent) = Path::new(&output_path).parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&output_path, &bytes)?;
        Ok(ImportResult::single(
            ctx.asset_id,
            "BinaryAsset",
            output_path,
            acacia_asset::hash_bytes(&bytes),
            Vec::new(),
        ))
    }
}

struct FailingAfterWriteImporter;

impl Importer for FailingAfterWriteImporter {
    fn metadata(&self) -> ImporterMetadata {
        test_importer_metadata("failing-after-write", &["fail"])
    }

    empty_settings_schema!();

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        let output_path = ctx.cache_path(ctx.asset_id);
        fs::write(output_path, b"partial").expect("write partial output");
        Err(AssetRegistryError::Import("forced failure".to_string()))
    }
}

struct CrossTargetOutputImporter;

impl Importer for CrossTargetOutputImporter {
    fn metadata(&self) -> ImporterMetadata {
        test_importer_metadata("test-cross-target-output", &["crosstarget"])
    }

    empty_settings_schema!();

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        let output_path = PathBuf::from(&ctx.cache_dir).join("other-target/artifact.bin");
        std::fs::create_dir_all(output_path.parent().unwrap())?;
        std::fs::write(&output_path, b"wrong target")?;
        Ok(ImportResult::single(
            ctx.asset_id,
            "BinaryAsset",
            output_path.to_string_lossy(),
            acacia_asset::hash_bytes(b"wrong target"),
            Vec::new(),
        ))
    }
}

fn test_importer_metadata(
    id: &'static str,
    extensions: &'static [&'static str],
) -> ImporterMetadata {
    ImporterMetadata::new(
        id,
        "v1",
        "acacia-core",
        extensions.iter().copied(),
        ImportStage::Source,
    )
}

struct HandoverImporter {
    id: &'static str,
    payload: &'static [u8],
}

impl Importer for HandoverImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            self.id,
            "same-algorithm",
            "acacia-core",
            ["handover"],
            ImportStage::Source,
        )
    }

    empty_settings_schema!();

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        let output_path = ctx.cache_path(ctx.asset_id);
        if let Some(parent) = Path::new(&output_path).parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&output_path, self.payload)?;
        Ok(ImportResult::single(
            ctx.asset_id,
            "BinaryAsset",
            output_path,
            acacia_asset::hash_bytes(self.payload),
            Vec::new(),
        ))
    }
}

struct ExtensionSwitchingImporter;

impl Importer for ExtensionSwitchingImporter {
    fn metadata(&self) -> ImporterMetadata {
        test_importer_metadata("test-extension-switching", &["switch"])
    }

    empty_settings_schema!();

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        let extension = fs::read_to_string(&ctx.source_path)?;
        let extension = extension.trim();
        if !matches!(extension, "bin" | "tex") {
            return Err(AssetRegistryError::Import(format!(
                "unsupported test output extension: {extension}"
            )));
        }
        let payload = format!("artifact:{extension}");
        let output_path = PathBuf::from(ctx.cache_path(ctx.asset_id)).with_extension(extension);
        if let Some(parent) = output_path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&output_path, payload.as_bytes())?;
        Ok(ImportResult::single(
            ctx.asset_id,
            "SwitchingAsset",
            output_path.to_string_lossy().to_string(),
            acacia_asset::hash_bytes(payload.as_bytes()),
            Vec::new(),
        ))
    }
}

type ExecutionCounts = Arc<Mutex<HashMap<String, usize>>>;

struct AggregateOrderImporter {
    latest_outputs: Arc<Mutex<HashMap<String, Vec<u8>>>>,
}

impl AggregateOrderImporter {
    fn new() -> Self {
        Self {
            latest_outputs: Arc::new(Mutex::new(HashMap::new())),
        }
    }
}

impl Importer for AggregateOrderImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "test-aggregate-order",
            "v1",
            "acacia-core",
            ["order"],
            ImportStage::Aggregate,
        )
    }

    empty_settings_schema!();

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        let source = Path::new(&ctx.source_path);
        let file_name = source
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| {
                AssetRegistryError::Import("test source has no file name".to_string())
            })?;
        let (payload, dependencies) = match file_name {
            "z-upstream.order" => (fs::read(source)?, Vec::new()),
            "b-middle.order" => {
                let upstream = self
                    .latest_outputs
                    .lock()
                    .expect("latest output lock")
                    .get("z-upstream.order")
                    .cloned()
                    .unwrap_or_else(|| b"missing-upstream".to_vec());
                (
                    [b"middle:".as_slice(), upstream.as_slice()].concat(),
                    vec![required_asset_reference(
                        ctx,
                        "project://assets/z-upstream.order",
                    )?],
                )
            }
            "a-downstream.order" => {
                let middle = self
                    .latest_outputs
                    .lock()
                    .expect("latest output lock")
                    .get("b-middle.order")
                    .cloned()
                    .unwrap_or_else(|| b"missing-middle".to_vec());
                (
                    [b"downstream:".as_slice(), middle.as_slice()].concat(),
                    vec![required_asset_reference(
                        ctx,
                        "project://assets/b-middle.order",
                    )?],
                )
            }
            other => {
                return Err(AssetRegistryError::Import(format!(
                    "unexpected aggregate-order source: {other}"
                )))
            }
        };
        self.latest_outputs
            .lock()
            .expect("latest output lock")
            .insert(file_name.to_string(), payload.clone());

        let output_path = ctx.cache_path(ctx.asset_id);
        if let Some(parent) = Path::new(&output_path).parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&output_path, &payload)?;
        Ok(ImportResult::single(
            ctx.asset_id,
            "AggregateOrderAsset",
            output_path,
            acacia_asset::hash_bytes(&payload),
            dependencies,
        ))
    }
}

struct DependencyChainImporter {
    executions: ExecutionCounts,
}

impl DependencyChainImporter {
    fn new() -> (Self, ExecutionCounts) {
        let executions = Arc::new(Mutex::new(HashMap::new()));
        (
            Self {
                executions: Arc::clone(&executions),
            },
            executions,
        )
    }
}

impl Importer for DependencyChainImporter {
    fn metadata(&self) -> ImporterMetadata {
        test_importer_metadata("test-dependency-chain", &["chain"])
    }

    empty_settings_schema!();

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        let source = Path::new(&ctx.source_path);
        let file_name = source
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| {
                AssetRegistryError::Import("test source has no file name".to_string())
            })?;
        *self
            .executions
            .lock()
            .expect("execution counter lock")
            .entry(file_name.to_string())
            .or_default() += 1;

        let leaf_value = dependency_leaf_value(ctx)?;
        let (payload, dependencies) = match file_name {
            "c-leaf.chain" => (leaf_value, Vec::new()),
            "b-middle.chain" => (
                [b"middle:".as_slice(), leaf_value.as_slice()].concat(),
                vec![required_asset_reference(
                    ctx,
                    "project://assets/c-leaf.chain",
                )?],
            ),
            "a-root.chain" => (
                [b"root:".as_slice(), leaf_value.as_slice()].concat(),
                vec![required_asset_reference(
                    ctx,
                    "project://assets/b-middle.chain",
                )?],
            ),
            other => {
                return Err(AssetRegistryError::Import(format!(
                    "unexpected dependency-chain source: {other}"
                )))
            }
        };

        let output_path = ctx.cache_path(ctx.asset_id);
        if let Some(parent) = Path::new(&output_path).parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&output_path, &payload)?;
        Ok(ImportResult::single(
            ctx.asset_id,
            "ChainAsset",
            output_path,
            acacia_asset::hash_bytes(&payload),
            dependencies,
        ))
    }
}

struct DependencyCycleImporter {
    executions: ExecutionCounts,
}

impl DependencyCycleImporter {
    fn new() -> (Self, ExecutionCounts) {
        let executions = Arc::new(Mutex::new(HashMap::new()));
        (
            Self {
                executions: Arc::clone(&executions),
            },
            executions,
        )
    }
}

impl Importer for DependencyCycleImporter {
    fn metadata(&self) -> ImporterMetadata {
        test_importer_metadata("test-dependency-cycle", &["cycle"])
    }

    empty_settings_schema!();

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        let source = Path::new(&ctx.source_path);
        let file_name = source
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| {
                AssetRegistryError::Import("test source has no file name".to_string())
            })?;
        let execution = {
            let mut executions = self.executions.lock().expect("execution counter lock");
            let execution = executions.entry(file_name.to_string()).or_default();
            *execution += 1;
            *execution
        };

        let dependency_reference = match file_name {
            "a-first.cycle" => "project://assets/z-last.cycle",
            "z-last.cycle" => "project://assets/a-first.cycle",
            other => {
                return Err(AssetRegistryError::Import(format!(
                    "unexpected dependency-cycle source: {other}"
                )))
            }
        };
        let dependency = required_asset_reference(ctx, dependency_reference)?;
        let mut payload = fs::read(source)?;
        payload.extend_from_slice(format!(":execution-{execution}").as_bytes());
        let output_path = ctx.cache_path(ctx.asset_id);
        if let Some(parent) = Path::new(&output_path).parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&output_path, &payload)?;
        Ok(ImportResult::single(
            ctx.asset_id,
            "CycleAsset",
            output_path,
            acacia_asset::hash_bytes(&payload),
            vec![dependency],
        ))
    }
}

fn dependency_leaf_value(ctx: &ImportContext) -> Result<Vec<u8>, AssetRegistryError> {
    let asset_dir = ctx
        .asset_dir
        .as_deref()
        .ok_or_else(|| AssetRegistryError::Import("test asset directory is missing".to_string()))?;
    let bytes = fs::read(Path::new(asset_dir).join("c-leaf.chain"))?;
    if bytes.starts_with(b"same:") {
        Ok(b"same".to_vec())
    } else {
        Ok(bytes)
    }
}

fn required_asset_reference(
    ctx: &ImportContext,
    reference: &str,
) -> Result<acacia_core::AssetId, AssetRegistryError> {
    ctx.resolve_asset_reference(reference).ok_or_else(|| {
        AssetRegistryError::Import(format!("test dependency did not resolve: {reference}"))
    })
}
