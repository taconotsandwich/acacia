//! Graph source compilation for the `.acaciadata` envelope.
//!
//! An authored `type = "Graph"` source is never catalogued as a runtime asset.
//! It is compiled by the registered domain compiler into a runtime artifact
//! (for the built-in shader domain, a WGSL `Shader`) plus a baked, immutable
//! `…#graph/view.acaciadata` [`GraphView`](acacia_graph_view) subasset that
//! the editor loads for authoring. When the source's domain has no registered
//! compiler the import fails explicitly rather than copying the topology
//! through.

mod view;

use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use acacia_asset::{
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportOutput,
    ImportResult, ImportTarget,
};
use acacia_core::AssetId;
use acacia_graph::{
    DiagnosticSeverity, GraphAssetResolveError, GraphAssetResolver, GraphCompileContext,
    GraphCompileFailure, GraphCompileOutput, GraphCompilerRegistry, GraphDiagnostics,
    GraphSourceDocument, GraphTargetProfile,
};
use acacia_graph_view_build::GRAPH_VIEW_ENCODER_VERSION;

use view::append_graph_view_output;

use acacia_import_core::source::AcaciaDataSource;
use acacia_import_core::typed_data::{TypedDataImporter, import_analysis};

const GRAPH_SOURCE_TYPE_NAME: &str = "Graph";
const GRAPH_HANDLER_VERSION: &str = "1";
const GRAPH_VIEW_OUTPUT_NAME: &str = "view.acaciadata";

/// Bakes authored `type = "Graph"` sources with the compiler of each source's
/// domain.
pub(crate) struct GraphImporter {
    compilers: GraphCompilerRegistry,
}

impl GraphImporter {
    pub(crate) fn new(compilers: GraphCompilerRegistry) -> Self {
        Self { compilers }
    }
}

impl TypedDataImporter for GraphImporter {
    fn type_name(&self) -> &'static str {
        GRAPH_SOURCE_TYPE_NAME
    }

    /// One parse of the graph feeds both the action variant and the
    /// dependency analysis.
    fn analyze(
        &self,
        request: &ImportAnalyzeRequest,
        source: AcaciaDataSource<'_>,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        let graph = parse_graph_source(request.source_path(), source.text())?;
        let variant = graph_action_variant(&self.compilers, request.source_path(), &graph)?;
        let analysis = import_analysis(&format!("handler:{GRAPH_SOURCE_TYPE_NAME}:{variant}"))?;
        Ok(analysis.with_asset_dependencies(analyze_graph_dependencies(
            request,
            &self.compilers,
            &graph,
        )?)?)
    }

    fn execute(
        &self,
        request: &ImportExecuteRequest,
        source: AcaciaDataSource<'_>,
    ) -> Result<ImportResult, AssetRegistryError> {
        import_graph(request, &self.compilers, source.text())
    }
}

/// Source-sensitive action variant for a `Graph` source: the handler version,
/// the authored domain, the selected domain compiler's version, and the baked
/// view encoder version. Missing compilers surface the same explicit error as
/// import so action evaluation never silently accepts an un-compilable graph.
fn graph_action_variant(
    compilers: &GraphCompilerRegistry,
    source_path: &str,
    graph_source: &GraphSourceDocument,
) -> Result<String, AssetRegistryError> {
    let domain = &graph_source.graph().domain.key;
    let compiler = compilers.get(domain).ok_or_else(|| {
        AssetRegistryError::Import(format!(
            "Graph source '{source_path}' uses domain '{domain}' but no Graph compiler is registered"
        ))
    })?;
    Ok(format!(
        "{GRAPH_HANDLER_VERSION}|domain:{domain}|compiler:{}|graph-view:{GRAPH_VIEW_ENCODER_VERSION}",
        compiler.version()
    ))
}

/// Parse an authored `Graph` source from the text the importer already read.
fn parse_graph_source(
    source_path: &str,
    text: &str,
) -> Result<GraphSourceDocument, AssetRegistryError> {
    GraphSourceDocument::parse_str(text).map_err(|error| {
        AssetRegistryError::Import(format!(
            "failed to parse Graph source '{source_path}': {error}"
        ))
    })
}

struct ImportGraphAssetResolver<'a> {
    source_asset: AssetId,
    known_assets: &'a HashSet<AssetId>,
}

impl GraphAssetResolver for ImportGraphAssetResolver<'_> {
    fn resolve(
        &mut self,
        asset: AssetId,
        _expected: Option<&acacia_graph::DescriptorRef>,
    ) -> Result<AssetId, GraphAssetResolveError> {
        if asset == AssetId::NIL {
            return Err(GraphAssetResolveError::Unresolved {
                asset,
                message: "the nil asset id is not a valid dependency".to_owned(),
            });
        }
        if asset == self.source_asset {
            return Err(GraphAssetResolveError::Unresolved {
                asset,
                message: "a Graph cannot depend on its own authored source".to_owned(),
            });
        }
        if !self.known_assets.contains(&asset) {
            return Err(GraphAssetResolveError::Unresolved {
                asset,
                message: "the asset id is not present in the project registry".to_owned(),
            });
        }
        Ok(asset)
    }
}

fn analyze_graph_dependencies(
    request: &ImportAnalyzeRequest,
    compilers: &GraphCompilerRegistry,
    source: &GraphSourceDocument,
) -> Result<Vec<AssetId>, AssetRegistryError> {
    let source_path = request.source_path();
    let domain = &source.graph().domain.key;
    let compiler = compilers.get(domain).ok_or_else(|| {
        AssetRegistryError::Import(format!(
            "Graph source '{source_path}' uses domain '{domain}' but no Graph compiler is registered"
        ))
    })?;
    let known_assets = request
        .asset_ids_by_key()
        .values()
        .copied()
        .collect::<HashSet<_>>();
    let mut resolver = ImportGraphAssetResolver {
        source_asset: request.asset_id(),
        known_assets: &known_assets,
    };
    let target = graph_target(request.target());
    let mut compile_context = GraphCompileContext::new(&target, &mut resolver);
    let compile_result = compiler.compile(source.graph(), &mut compile_context);
    let (context_dependencies, context_diagnostics) = compile_context.finish();
    let output = compile_result.map_err(|failure| {
        graph_compile_failure(source_path, domain.as_str(), failure, &context_diagnostics)
    })?;
    if context_diagnostics.has_errors() {
        return Err(AssetRegistryError::Import(format!(
            "Graph compilation of '{source_path}' for domain '{domain}' reported errors: {}",
            graph_diagnostics_summary(&context_diagnostics)
        )));
    }
    let mut dependencies = context_dependencies;
    dependencies.extend(output.dependencies);
    dependencies.sort_by_key(AssetId::uuid);
    dependencies.dedup();
    for dependency in &dependencies {
        if !known_assets.contains(dependency) {
            return Err(AssetRegistryError::Import(format!(
                "Graph source '{source_path}' emitted dependency {dependency} outside the project registry"
            )));
        }
    }
    Ok(dependencies)
}

fn graph_target(target: &ImportTarget) -> GraphTargetProfile {
    let mut graph_target = GraphTargetProfile {
        name: target.cache_key(),
        ..Default::default()
    };
    graph_target.properties.insert(
        "target_sha256".to_owned(),
        toml::Value::String(target.sha256().to_string()),
    );
    graph_target.properties.insert(
        "max_texture_size".to_owned(),
        toml::Value::Integer(i64::from(target.max_texture_size())),
    );
    graph_target
}

fn import_graph(
    ctx: &ImportExecuteRequest,
    compilers: &GraphCompilerRegistry,
    text: &str,
) -> Result<ImportResult, AssetRegistryError> {
    let source = parse_graph_source(ctx.source_path(), text)?;
    let domain = &source.graph().domain.key;
    let compiler = compilers.get(domain).ok_or_else(|| {
        AssetRegistryError::Import(format!(
            "Graph source '{}' uses domain '{}' but no Graph compiler is registered",
            ctx.source_path(),
            domain
        ))
    })?;

    let target = graph_target(ctx.target());
    let declared_dependencies = ctx
        .asset_dependencies()
        .iter()
        .map(acacia_asset::ImportAssetDependency::asset_id)
        .collect::<Vec<_>>();
    let known_assets = declared_dependencies.iter().copied().collect();
    let mut resolver = ImportGraphAssetResolver {
        source_asset: ctx.asset_id(),
        known_assets: &known_assets,
    };
    let mut compile_context = GraphCompileContext::new(&target, &mut resolver);
    let compile_result = compiler.compile(source.graph(), &mut compile_context);
    let (context_dependencies, context_diagnostics) = compile_context.finish();

    let mut output = match compile_result {
        Ok(output) => output,
        Err(failure) => {
            return Err(graph_compile_failure(
                ctx.source_path(),
                domain.as_str(),
                failure,
                &context_diagnostics,
            ));
        }
    };
    if context_diagnostics.has_errors() {
        return Err(AssetRegistryError::Import(format!(
            "Graph compilation of '{}' for domain '{}' reported errors: {}",
            ctx.source_path(),
            domain,
            graph_diagnostics_summary(&context_diagnostics)
        )));
    }

    append_graph_view_output(&source, ctx.source_path(), &mut output)?;

    validate_graph_compile_output(ctx.source_path(), &output)?;

    let mut executed_dependencies = context_dependencies;
    executed_dependencies.extend(output.dependencies.iter().copied());
    executed_dependencies.sort_by_key(AssetId::uuid);
    executed_dependencies.dedup();
    if executed_dependencies != declared_dependencies {
        return Err(AssetRegistryError::Import(format!(
            "Graph execution of '{}' used dependencies not matching its analysis",
            ctx.source_path()
        )));
    }

    install_graph_outputs(ctx, output, executed_dependencies)
}

fn graph_compile_failure(
    source_path: &str,
    domain: &str,
    failure: GraphCompileFailure,
    context_diagnostics: &GraphDiagnostics,
) -> AssetRegistryError {
    let mut summaries = Vec::new();
    if !failure.diagnostics.is_empty() {
        summaries.push(graph_diagnostics_summary(&failure.diagnostics));
    }
    if !context_diagnostics.is_empty() {
        summaries.push(graph_diagnostics_summary(context_diagnostics));
    }
    let suffix = if summaries.is_empty() {
        String::new()
    } else {
        format!(" ({})", summaries.join("; "))
    };
    AssetRegistryError::Import(format!(
        "Graph compilation of '{source_path}' for domain '{domain}' failed: {}{suffix}",
        failure.message
    ))
}

fn graph_diagnostics_summary(diagnostics: &GraphDiagnostics) -> String {
    diagnostics
        .iter()
        .map(|diagnostic| {
            let severity = match diagnostic.severity {
                DiagnosticSeverity::Info => "info",
                DiagnosticSeverity::Warning => "warning",
                DiagnosticSeverity::Error => "error",
            };
            let code = &diagnostic.code;
            match diagnostic.element {
                Some(element) => format!("{severity} {code} on {element}: {}", diagnostic.message),
                None => format!("{severity} {code}: {}", diagnostic.message),
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn validate_graph_compile_output(
    source_path: &str,
    output: &GraphCompileOutput,
) -> Result<(), AssetRegistryError> {
    validate_compiled_type_name(source_path, "primary", &output.type_name)?;
    let mut names = HashSet::new();
    for auxiliary in &output.auxiliary_outputs {
        if auxiliary.name.is_empty()
            || auxiliary.name == "."
            || auxiliary.name == ".."
            || auxiliary
                .name
                .chars()
                .any(|character| !(character.is_ascii_alphanumeric() || "._-".contains(character)))
        {
            return Err(AssetRegistryError::Import(format!(
                "Graph compiler output for '{source_path}' has unsafe auxiliary name '{}'",
                auxiliary.name
            )));
        }
        if auxiliary
            .name
            .rsplit_once('.')
            .is_none_or(|(_, extension)| extension.is_empty())
        {
            return Err(AssetRegistryError::Import(format!(
                "Graph compiler output for '{source_path}' has no loader suffix in auxiliary name '{}'",
                auxiliary.name
            )));
        }
        if !names.insert(auxiliary.name.clone()) {
            return Err(AssetRegistryError::Import(format!(
                "Graph compiler output for '{source_path}' repeats auxiliary name '{}'",
                auxiliary.name
            )));
        }
        validate_compiled_type_name(source_path, &auxiliary.name, &auxiliary.type_name)?;
    }
    Ok(())
}

fn validate_compiled_type_name(
    source_path: &str,
    output_name: &str,
    type_name: &str,
) -> Result<(), AssetRegistryError> {
    if type_name.trim().is_empty() {
        return Err(AssetRegistryError::Import(format!(
            "Graph compiler output '{output_name}' for '{source_path}' has an empty runtime type"
        )));
    }
    if type_name == GRAPH_SOURCE_TYPE_NAME {
        return Err(AssetRegistryError::Import(format!(
            "Graph compiler output '{output_name}' for '{source_path}' cannot retain the authoring-only runtime type '{GRAPH_SOURCE_TYPE_NAME}'"
        )));
    }
    Ok(())
}

struct PendingGraphArtifact {
    final_path: PathBuf,
    staged_path: PathBuf,
    backup_path: Option<PathBuf>,
    bytes: Vec<u8>,
    asset_id: AssetId,
    subasset: Option<String>,
    type_name: String,
}

fn install_graph_outputs(
    ctx: &ImportExecuteRequest,
    output: GraphCompileOutput,
    dependencies: Vec<AssetId>,
) -> Result<ImportResult, AssetRegistryError> {
    let primary_path = PathBuf::from(ctx.output_path(ctx.asset_id()));
    let parent = primary_path
        .parent()
        .ok_or_else(|| AssetRegistryError::Import("Graph cache path has no parent".to_owned()))?
        .to_path_buf();
    fs::create_dir_all(&parent)?;

    let nonce = uuid::Uuid::new_v4();
    let mut artifacts = Vec::with_capacity(1 + output.auxiliary_outputs.len());
    artifacts.push(PendingGraphArtifact {
        staged_path: graph_side_path(&primary_path, "stage", nonce, 0)?,
        final_path: primary_path,
        backup_path: None,
        bytes: output.bytes,
        asset_id: ctx.asset_id(),
        subasset: None,
        type_name: output.type_name,
    });
    for (index, auxiliary) in output.auxiliary_outputs.into_iter().enumerate() {
        let fragment = format!("graph/{}", auxiliary.name);
        let asset_id = ctx.subasset_id(&fragment)?;
        // Cache artifacts are addressed by asset id, not by source fragment.
        // Keeping every Graph subasset at the standard `<id>.acaciadata` location
        // makes development loading, packing, and hot-reload lookup use the
        // same path contract as all other imported assets.
        let final_path = PathBuf::from(ctx.output_path(asset_id));
        artifacts.push(PendingGraphArtifact {
            staged_path: graph_side_path(&final_path, "stage", nonce, index + 1)?,
            final_path,
            backup_path: None,
            bytes: auxiliary.bytes,
            asset_id,
            subasset: Some(fragment),
            type_name: auxiliary.type_name,
        });
    }

    if let Err(error) = stage_graph_artifacts(&mut artifacts, nonce) {
        cleanup_graph_side_files(&artifacts);
        return Err(error);
    }
    if let Err(error) = commit_graph_artifacts(&artifacts, &parent) {
        rollback_graph_artifacts(&artifacts);
        cleanup_graph_side_files(&artifacts);
        return Err(error);
    }
    cleanup_graph_side_files(&artifacts);

    let outputs = artifacts
        .iter()
        .map(|artifact| ImportOutput {
            asset_id: artifact.asset_id,
            subasset: artifact.subasset.clone(),
            type_name: artifact.type_name.clone(),
            output_path: artifact.final_path.to_string_lossy().to_string(),
            dependencies: dependencies.clone(),
        })
        .collect::<Vec<_>>();
    Ok(ImportResult { outputs })
}

fn graph_side_path(
    final_path: &Path,
    role: &str,
    nonce: uuid::Uuid,
    index: usize,
) -> Result<PathBuf, AssetRegistryError> {
    let parent = final_path.parent().ok_or_else(|| {
        AssetRegistryError::Import("Graph artifact path has no parent".to_owned())
    })?;
    let file_name = final_path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| AssetRegistryError::Import("Graph artifact name is not UTF-8".to_owned()))?;
    Ok(parent.join(format!(".{file_name}.graph-{role}-{nonce}-{index}")))
}

fn stage_graph_artifacts(
    artifacts: &mut [PendingGraphArtifact],
    nonce: uuid::Uuid,
) -> Result<(), AssetRegistryError> {
    for (index, artifact) in artifacts.iter_mut().enumerate() {
        let mut staged = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&artifact.staged_path)?;
        staged.write_all(&artifact.bytes)?;
        staged.sync_all()?;

        if artifact.final_path.exists() {
            let backup = graph_side_path(&artifact.final_path, "backup", nonce, index)?;
            fs::copy(&artifact.final_path, &backup)?;
            File::open(&backup)?.sync_all()?;
            artifact.backup_path = Some(backup);
        }
    }
    Ok(())
}

fn commit_graph_artifacts(
    artifacts: &[PendingGraphArtifact],
    parent: &Path,
) -> Result<(), AssetRegistryError> {
    for artifact in artifacts {
        fs::rename(&artifact.staged_path, &artifact.final_path)?;
    }
    // On Unix this persists the directory entries as well as the already
    // fsynced file contents. Platforms that cannot open directories simply
    // retain the atomic rename guarantee.
    if let Ok(directory) = File::open(parent) {
        directory.sync_all()?;
    }
    Ok(())
}

fn rollback_graph_artifacts(artifacts: &[PendingGraphArtifact]) {
    for artifact in artifacts.iter().rev() {
        if let Some(backup) = &artifact.backup_path {
            if backup.exists() {
                let _ = fs::rename(backup, &artifact.final_path);
            }
        } else if !artifact.staged_path.exists() {
            let _ = fs::remove_file(&artifact.final_path);
        }
    }
}

fn cleanup_graph_side_files(artifacts: &[PendingGraphArtifact]) {
    for artifact in artifacts {
        if artifact.staged_path.exists() {
            let _ = fs::remove_file(&artifact.staged_path);
        }
        if let Some(backup) = &artifact.backup_path
            && backup.exists()
        {
            let _ = fs::remove_file(backup);
        }
    }
}

#[cfg(test)]
#[path = "tests/acaciadata_graph/mod.rs"]
mod tests;
