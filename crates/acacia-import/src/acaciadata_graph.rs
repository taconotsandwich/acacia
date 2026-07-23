//! Graph source compilation for the `.acaciadata` envelope.
//!
//! An authored `type = "Graph"` source is never catalogued as a runtime asset.
//! It is compiled by the registered domain compiler into a runtime artifact
//! (for the built-in shader domain, a WGSL `Shader`) plus a baked, immutable
//! `…#graph/view.acgv` [`GraphView`](acacia_graph_view) subasset that the editor
//! loads for authoring. When the source's domain has no registered compiler the
//! import fails explicitly rather than copying the topology through.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use acacia_asset::{hash_bytes, AssetRegistryError, ImportContext, ImportOutput, ImportResult};
use acacia_core::AssetId;
use acacia_graph::{
    DiagnosticSeverity, GraphAssetResolveError, GraphAssetResolver, GraphAuxiliaryOutput,
    GraphCompileContext, GraphCompileFailure, GraphCompileOutput, GraphCompilerRegistry,
    GraphDiagnostics, GraphDocument, GraphSourceDocument, GraphTargetProfile, GraphValue,
    PortCapacity, PortDirection, VariableScope,
};
use acacia_graph_view_build::{
    encode_graph_view_asset, GraphViewDescriptorSnapshot, GraphViewEdgeId, GraphViewEdgeSnapshot,
    GraphViewEndpointSnapshot, GraphViewGraphId, GraphViewGroupId, GraphViewGroupSnapshot,
    GraphViewNodeId, GraphViewNodeSnapshot, GraphViewNoteId, GraphViewNoteSnapshot,
    GraphViewPortCapacity, GraphViewPortDirection, GraphViewPortId, GraphViewPortSnapshot,
    GraphViewSnapshot, GraphViewVariableId, GraphViewVariableScope, GraphViewVariableSnapshot,
    GRAPH_VIEW_ENCODER_VERSION,
};

pub(crate) const GRAPH_SOURCE_TYPE_NAME: &str = "Graph";
const GRAPH_HANDLER_VERSION: &str = "2";
const GRAPH_VIEW_OUTPUT_NAME: &str = "view.acgv";
const GRAPH_VIEW_RUNTIME_TYPE: &str = "GraphView";

/// Source-sensitive fingerprint salt for a `Graph` source: the handler version,
/// the authored domain, the selected domain compiler's version, and the baked
/// view encoder version. Missing compilers surface the same explicit error as
/// import so a stale check can never silently accept an un-compilable graph.
pub(crate) fn graph_fingerprint_salt(
    compilers: &GraphCompilerRegistry,
    source: &Path,
) -> Result<String, AssetRegistryError> {
    let source_display = source.display().to_string();
    let bytes = fs::read(source)?;
    let graph_source = GraphSourceDocument::parse(&bytes).map_err(|error| {
        AssetRegistryError::Import(format!(
            "failed to parse Graph source '{source_display}': {error}"
        ))
    })?;
    let domain = &graph_source.graph().domain.key;
    let compiler = compilers.get(domain).ok_or_else(|| {
        AssetRegistryError::Import(format!(
            "Graph source '{source_display}' uses domain '{domain}' but no Graph compiler is registered"
        ))
    })?;
    Ok(format!(
        "{GRAPH_HANDLER_VERSION}|domain:{domain}|compiler:{}|graph-view:{GRAPH_VIEW_ENCODER_VERSION}",
        compiler.version()
    ))
}

struct ImportGraphAssetResolver<'a> {
    source_asset: AssetId,
    known_assets: &'a HashMap<String, AssetId>,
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
        if !self.known_assets.values().any(|known| *known == asset) {
            return Err(GraphAssetResolveError::Unresolved {
                asset,
                message: "the asset id is not present in the project registry".to_owned(),
            });
        }
        Ok(asset)
    }
}

pub(crate) fn import_graph(
    ctx: &mut ImportContext,
    compilers: &GraphCompilerRegistry,
) -> Result<ImportResult, AssetRegistryError> {
    let bytes = fs::read(&ctx.source_path)?;
    let source = GraphSourceDocument::parse(&bytes).map_err(|error| {
        AssetRegistryError::Import(format!(
            "failed to parse Graph source '{}': {error}",
            ctx.source_path
        ))
    })?;
    let domain = &source.graph().domain.key;
    let compiler = compilers.get(domain).ok_or_else(|| {
        AssetRegistryError::Import(format!(
            "Graph source '{}' uses domain '{}' but no Graph compiler is registered",
            ctx.source_path, domain
        ))
    })?;

    let mut target = GraphTargetProfile {
        name: ctx.target.cache_key(),
        ..Default::default()
    };
    target.properties.insert(
        "profile_fingerprint".to_owned(),
        toml::Value::String(ctx.target.fingerprint()),
    );
    target.properties.insert(
        "max_texture_size".to_owned(),
        toml::Value::Integer(i64::from(ctx.target.max_texture_size())),
    );

    let mut resolver = ImportGraphAssetResolver {
        source_asset: ctx.asset_id,
        known_assets: &ctx.asset_ids_by_path,
    };
    let mut compile_context = GraphCompileContext::new(&target, &mut resolver);
    let compile_result = compiler.compile(source.graph(), &mut compile_context);
    let (context_dependencies, context_diagnostics) = compile_context.finish();

    let mut output = match compile_result {
        Ok(output) => output,
        Err(failure) => {
            return Err(graph_compile_failure(
                &ctx.source_path,
                domain.as_str(),
                failure,
                &context_diagnostics,
            ));
        }
    };
    if context_diagnostics.has_errors() {
        return Err(AssetRegistryError::Import(format!(
            "Graph compilation of '{}' for domain '{}' reported errors: {}",
            ctx.source_path,
            domain,
            graph_diagnostics_summary(&context_diagnostics)
        )));
    }

    append_graph_view_output(&source, &ctx.source_path, &mut output)?;

    validate_graph_compile_output(&ctx.source_path, &output)?;

    let mut dependencies = std::mem::take(&mut ctx.dependencies);
    dependencies.extend(context_dependencies);
    dependencies.extend(output.dependencies.iter().copied());
    let mut seen_dependencies = HashSet::new();
    dependencies.retain(|dependency| seen_dependencies.insert(*dependency));
    dependencies.sort_by_key(AssetId::uuid);

    install_graph_outputs(ctx, output, dependencies)
}

fn append_graph_view_output(
    source: &GraphSourceDocument,
    source_path: &str,
    output: &mut GraphCompileOutput,
) -> Result<(), AssetRegistryError> {
    let title = Path::new(source_path)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .filter(|stem| !stem.is_empty())
        .unwrap_or("Graph")
        .to_owned();
    let snapshot = graph_view_snapshot(source.graph(), title);
    let bytes = encode_graph_view_asset(&snapshot).map_err(|error| {
        AssetRegistryError::Import(format!(
            "failed to bake immutable GraphView for '{source_path}': {error}"
        ))
    })?;
    output.auxiliary_outputs.push(GraphAuxiliaryOutput {
        name: GRAPH_VIEW_OUTPUT_NAME.to_owned(),
        type_name: GRAPH_VIEW_RUNTIME_TYPE.to_owned(),
        bytes,
    });
    Ok(())
}

fn graph_view_snapshot(graph: &GraphDocument, title: String) -> GraphViewSnapshot {
    GraphViewSnapshot {
        graph_id: GraphViewGraphId::from_uuid(graph.id.uuid()),
        domain: graph_view_descriptor(graph.domain.key.as_str()),
        domain_version: graph.domain_version,
        title,
        nodes: graph
            .nodes
            .iter()
            .map(|node| GraphViewNodeSnapshot {
                id: GraphViewNodeId::from_uuid(node.id.uuid()),
                descriptor: graph_view_descriptor(node.kind.key.as_str()),
                category: graph_view_category(node.kind.key.as_str()),
                icon: None,
                summary: None,
                position: node.position,
                size: node.authored_size.unwrap_or_else(|| {
                    let input_count = node
                        .ports
                        .iter()
                        .filter(|port| port.direction == PortDirection::Input)
                        .count();
                    let output_count = node
                        .ports
                        .iter()
                        .filter(|port| port.direction == PortDirection::Output)
                        .count();
                    let port_rows = input_count.max(output_count).max(1) as f32;
                    [
                        216.0,
                        (54.0 + port_rows * 22.0 + node.properties.len() as f32 * 30.0).max(74.0),
                    ]
                }),
                parent: node
                    .parent
                    .map(|parent| GraphViewNodeId::from_uuid(parent.uuid())),
                ports: node
                    .ports
                    .iter()
                    .map(|port| GraphViewPortSnapshot {
                        id: GraphViewPortId::from_uuid(port.id.uuid()),
                        descriptor: graph_view_descriptor(port.definition.key.as_str()),
                        data_type: graph_view_descriptor(port.data_type.key.as_str()),
                        direction: match port.direction {
                            PortDirection::Input => GraphViewPortDirection::Input,
                            PortDirection::Output => GraphViewPortDirection::Output,
                        },
                        capacity: match port.capacity {
                            PortCapacity::None => GraphViewPortCapacity::None,
                            PortCapacity::Single => GraphViewPortCapacity::Single,
                            PortCapacity::Multi => GraphViewPortCapacity::Multi,
                        },
                        order: port.order,
                        value_preview: port.default_value.as_ref().map(graph_view_value_preview),
                    })
                    .collect(),
            })
            .collect(),
        edges: graph
            .edges
            .iter()
            .map(|edge| GraphViewEdgeSnapshot {
                id: GraphViewEdgeId::from_uuid(edge.id.uuid()),
                descriptor: graph_view_descriptor(edge.kind.key.as_str()),
                from: GraphViewEndpointSnapshot {
                    node: GraphViewNodeId::from_uuid(edge.from.node.uuid()),
                    port: edge
                        .from
                        .port
                        .map(|port| GraphViewPortId::from_uuid(port.uuid())),
                },
                to: GraphViewEndpointSnapshot {
                    node: GraphViewNodeId::from_uuid(edge.to.node.uuid()),
                    port: edge
                        .to
                        .port
                        .map(|port| GraphViewPortId::from_uuid(port.uuid())),
                },
                order: edge.order,
            })
            .collect(),
        variables: graph
            .variables
            .iter()
            .map(|variable| GraphViewVariableSnapshot {
                id: GraphViewVariableId::from_uuid(variable.id.uuid()),
                name: variable.name.clone(),
                data_type: graph_view_descriptor(variable.data_type.key.as_str()),
                scope: match variable.scope {
                    VariableScope::Local => GraphViewVariableScope::Local,
                    VariableScope::Input => GraphViewVariableScope::Input,
                    VariableScope::Output => GraphViewVariableScope::Output,
                },
                order: variable.order,
                value_preview: variable
                    .default_value
                    .as_ref()
                    .map(graph_view_value_preview),
            })
            .collect(),
        groups: graph
            .groups
            .iter()
            .map(|group| GraphViewGroupSnapshot {
                id: GraphViewGroupId::from_uuid(group.id.uuid()),
                title: group.title.clone(),
                bounds: group.bounds,
                members: group
                    .members
                    .iter()
                    .map(|member| GraphViewNodeId::from_uuid(member.uuid()))
                    .collect(),
            })
            .collect(),
        notes: graph
            .notes
            .iter()
            .map(|note| GraphViewNoteSnapshot {
                id: GraphViewNoteId::from_uuid(note.id.uuid()),
                title: note.title.clone(),
                text: note.text.clone(),
                position: note.position,
                size: note.size,
            })
            .collect(),
    }
}

fn graph_view_descriptor(key: &str) -> GraphViewDescriptorSnapshot {
    GraphViewDescriptorSnapshot {
        key: key.to_owned(),
        label: graph_view_label(key),
        color: None,
    }
}

fn graph_view_label(key: &str) -> String {
    let leaf = key.rsplit(['.', '/', ':']).next().unwrap_or(key);
    let mut label = String::with_capacity(leaf.len());
    let mut uppercase_next = true;
    for character in leaf.chars() {
        if matches!(character, '_' | '-') {
            if !label.ends_with(' ') && !label.is_empty() {
                label.push(' ');
            }
            uppercase_next = true;
        } else if uppercase_next {
            label.extend(character.to_uppercase());
            uppercase_next = false;
        } else {
            label.push(character);
        }
    }
    if label.is_empty() {
        key.to_owned()
    } else {
        label
    }
}

fn graph_view_category(key: &str) -> String {
    let mut parts = key.split(['.', '/', ':']).collect::<Vec<_>>();
    if parts.len() > 1 {
        parts.pop();
    }
    parts
        .last()
        .map_or_else(|| "Graph".to_owned(), |part| graph_view_label(part))
}

fn graph_view_value_preview(value: &GraphValue) -> String {
    const MAX_PREVIEW_CHARS: usize = 256;
    let value = match value {
        GraphValue::Bool(value) => value.to_string(),
        GraphValue::I64(value) => value.to_string(),
        GraphValue::U64(value) => value.to_string(),
        GraphValue::F64(value) => value.to_string(),
        GraphValue::String(value) => value.clone(),
        GraphValue::Enum(value) => value.to_string(),
        GraphValue::Flags(values) => values
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", "),
        GraphValue::Vec2(value) => format!("{}, {}", value[0], value[1]),
        GraphValue::Vec3(value) => format!("{}, {}, {}", value[0], value[1], value[2]),
        GraphValue::Vec4(value) | GraphValue::Color(value) | GraphValue::Rect(value) => {
            format!("{}, {}, {}, {}", value[0], value[1], value[2], value[3])
        }
        GraphValue::Asset(value) => value.asset.to_string(),
        GraphValue::Graph(value) => value.to_string(),
        GraphValue::Node(value) => value.to_string(),
        GraphValue::Variable(value) => value.to_string(),
        GraphValue::List(value) => format!("{} values", value.values.len()),
        GraphValue::Map(value) => format!("{} entries", value.values.len()),
        GraphValue::Opaque(_) => "opaque value".to_owned(),
    };
    let mut chars = value.chars();
    let preview = chars.by_ref().take(MAX_PREVIEW_CHARS).collect::<String>();
    if chars.next().is_some() {
        format!("{preview}…")
    } else {
        preview
    }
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
            format!("{severity} {}: {}", diagnostic.code, diagnostic.message)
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
    ctx: &ImportContext,
    output: GraphCompileOutput,
    dependencies: Vec<AssetId>,
) -> Result<ImportResult, AssetRegistryError> {
    let primary_path = PathBuf::from(ctx.cache_path(ctx.asset_id));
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
        asset_id: ctx.asset_id,
        subasset: None,
        type_name: output.type_name,
    });
    for (index, auxiliary) in output.auxiliary_outputs.into_iter().enumerate() {
        let fragment = format!("graph/{}", auxiliary.name);
        let asset_id = ctx.subasset_id(&fragment);
        // Cache artifacts are addressed by asset id, not by source fragment.
        // Keeping every Graph subasset at the standard `<id>.bin` location
        // makes development loading, packing, and hot-reload lookup use the
        // same path contract as all other imported assets.
        let final_path = PathBuf::from(ctx.cache_path(asset_id));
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
            output_hash: hash_bytes(&artifact.bytes),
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
        if let Some(backup) = &artifact.backup_path {
            if backup.exists() {
                let _ = fs::remove_file(backup);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acaciadata_importer::AcaciaDataImporter;
    use acacia_graph::{descriptor, GraphCompiler, GraphDiagnostic};
    use std::sync::Arc;
    use tempfile::TempDir;

    const MINIMAL_GRAPH: &[u8] =
        include_bytes!("../../acacia-graph/tests/fixtures/minimal.acaciadata");

    struct FakeCompiler {
        version: &'static str,
        bytes: &'static [u8],
        failure: bool,
        authoring_type: bool,
    }

    impl GraphCompiler for FakeCompiler {
        fn domain(&self) -> acacia_graph::DescriptorRef {
            descriptor("acacia.test").unwrap()
        }

        fn version(&self) -> &'static str {
            self.version
        }

        fn compile(
            &self,
            _graph: &GraphDocument,
            _context: &mut GraphCompileContext<'_>,
        ) -> Result<GraphCompileOutput, GraphCompileFailure> {
            if self.failure {
                let mut failure = GraphCompileFailure::new("intentional test failure");
                failure.diagnostics.push(GraphDiagnostic::error(
                    "test.failure",
                    "the previous artifact must survive",
                ));
                return Err(failure);
            }
            let mut output = GraphCompileOutput::new(
                if self.authoring_type {
                    "Graph"
                } else {
                    "Shader"
                },
                self.bytes.to_vec(),
            );
            output.auxiliary_outputs.push(GraphAuxiliaryOutput {
                name: "reflection.shader-reflection".to_owned(),
                type_name: "ShaderReflection".to_owned(),
                bytes: b"reflection".to_vec(),
            });
            Ok(output)
        }
    }

    fn compiler_registry(compiler: FakeCompiler) -> GraphCompilerRegistry {
        let mut registry = GraphCompilerRegistry::new();
        registry.register(Arc::new(compiler)).unwrap();
        registry
    }

    fn importer_with(compiler: FakeCompiler) -> AcaciaDataImporter {
        AcaciaDataImporter::default().with_graph_compilers(compiler_registry(compiler))
    }

    fn graph_context(temp: &TempDir) -> ImportContext {
        let source = temp.path().join("material.acaciadata");
        fs::write(&source, MINIMAL_GRAPH).unwrap();
        ImportContext::new(
            AssetId::from_stable_name("asset://test/material"),
            source.to_string_lossy(),
            temp.path().join("cache").to_string_lossy(),
            acacia_asset::ImporterSettings::empty(),
        )
    }

    #[test]
    fn graph_is_reserved_even_without_a_domain_compiler() {
        use acacia_asset::Importer;
        let temp = TempDir::new().unwrap();
        let mut context = graph_context(&temp);
        let importer = AcaciaDataImporter::default();

        let error = importer
            .import(&mut context)
            .err()
            .expect("Graph import must fail without a compiler")
            .to_string();
        assert!(error.contains("no Graph compiler is registered"), "{error}");
        assert!(!Path::new(&context.cache_path(context.asset_id)).exists());
    }

    #[test]
    fn graph_compiler_output_is_installed_as_domain_runtime_assets() {
        use acacia_asset::Importer;
        let temp = TempDir::new().unwrap();
        let mut context = graph_context(&temp);
        let importer = importer_with(FakeCompiler {
            version: "fake-1",
            bytes: b"compiled-wgsl",
            failure: false,
            authoring_type: false,
        });

        let result = importer.import(&mut context).unwrap();
        assert_eq!(result.outputs.len(), 3);
        assert_eq!(result.outputs[0].type_name, "Shader");
        assert_eq!(
            fs::read(&result.outputs[0].output_path).unwrap(),
            b"compiled-wgsl"
        );
        assert_eq!(result.outputs[1].type_name, "ShaderReflection");
        assert_eq!(
            result.outputs[1].subasset.as_deref(),
            Some("graph/reflection.shader-reflection")
        );
        assert_eq!(
            fs::read(&result.outputs[1].output_path).unwrap(),
            b"reflection"
        );
        assert_eq!(result.outputs[2].type_name, "GraphView");
        assert_eq!(
            result.outputs[2].subasset.as_deref(),
            Some("graph/view.acgv")
        );
        let view_bytes = fs::read(&result.outputs[2].output_path).unwrap();
        let view = acacia_graph_view::decode_graph_view_asset(&view_bytes).unwrap();
        assert_eq!(view.domain().key(), "acacia.test");
    }

    #[test]
    fn graph_fingerprint_includes_selected_domain_compiler_version() {
        use acacia_asset::Importer;
        let temp = TempDir::new().unwrap();
        let context = graph_context(&temp);
        let source = Path::new(&context.source_path);
        let one = importer_with(FakeCompiler {
            version: "fake-1",
            bytes: b"one",
            failure: false,
            authoring_type: false,
        });
        let two = importer_with(FakeCompiler {
            version: "fake-2",
            bytes: b"two",
            failure: false,
            authoring_type: false,
        });

        let one_salt = one.fingerprint_salt(source).unwrap();
        let two_salt = two.fingerprint_salt(source).unwrap();
        assert!(one_salt.contains("domain:acacia.test"));
        assert!(one_salt.contains("compiler:fake-1"));
        assert_ne!(one_salt, two_salt);
    }

    #[test]
    fn failed_recompile_preserves_the_exact_last_good_primary_artifact() {
        use acacia_asset::Importer;
        let temp = TempDir::new().unwrap();
        let mut context = graph_context(&temp);
        let good = importer_with(FakeCompiler {
            version: "good",
            bytes: b"last-good",
            failure: false,
            authoring_type: false,
        });
        let result = good.import(&mut context).unwrap();
        let primary_path = result.outputs[0].output_path.clone();

        let failing = importer_with(FakeCompiler {
            version: "bad",
            bytes: b"must-not-land",
            failure: true,
            authoring_type: false,
        });
        let error = failing
            .import(&mut context)
            .err()
            .expect("fake compiler must fail")
            .to_string();
        assert!(error.contains("intentional test failure"));
        assert_eq!(fs::read(primary_path).unwrap(), b"last-good");
    }

    #[test]
    fn compiler_cannot_publish_graph_as_a_runtime_type() {
        use acacia_asset::Importer;
        let temp = TempDir::new().unwrap();
        let mut context = graph_context(&temp);
        let primary_path = context.cache_path(context.asset_id);
        fs::create_dir_all(Path::new(&primary_path).parent().unwrap()).unwrap();
        fs::write(&primary_path, b"existing").unwrap();
        let importer = importer_with(FakeCompiler {
            version: "invalid",
            bytes: b"authored-topology",
            failure: false,
            authoring_type: true,
        });

        let error = importer
            .import(&mut context)
            .err()
            .expect("Graph runtime type must be rejected")
            .to_string();
        assert!(
            error.contains("authoring-only runtime type 'Graph'"),
            "{error}"
        );
        assert_eq!(fs::read(primary_path).unwrap(), b"existing");
    }

    #[test]
    fn wrong_graph_schema_never_falls_through_to_copy() {
        use acacia_asset::Importer;
        let temp = TempDir::new().unwrap();
        let mut context = graph_context(&temp);
        let invalid = String::from_utf8(MINIMAL_GRAPH.to_vec())
            .unwrap()
            .replace("acacia.graph.v1", "acacia.graph.v999");
        fs::write(&context.source_path, invalid).unwrap();
        let importer = AcaciaDataImporter::default();

        let error = importer
            .import(&mut context)
            .err()
            .expect("wrong Graph schema must fail")
            .to_string();
        assert!(
            error.contains("schema must be 'acacia.graph.v1'"),
            "{error}"
        );
        assert!(!Path::new(&context.cache_path(context.asset_id)).exists());
    }
}
