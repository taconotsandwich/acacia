//! A Graph compiler that builds on other Graphs reads their sources, and
//! every source it reads is an input of the import.

use std::collections::BTreeMap;
use std::path::PathBuf;

use acacia_asset::{
    AssetKey, ImportActionIdentity, ImportAnalyzeRequest, ImportAssetDependency, ImportSourceInput, ImporterSettings,
    hash_file,
};
use acacia_graph::{GRAPH_FORMAT_VERSION, GRAPH_SCHEMA, GraphValue};

use super::*;

const SUBGRAPH_SETTING: &str = "acacia.test.property.subgraph";

/// Reads the Graph its source names in its subgraph setting, then the one
/// that Graph names, until a Graph names none.
struct SourceReader;

impl GraphCompiler for SourceReader {
    fn domain(&self) -> acacia_graph::DescriptorRef {
        descriptor("acacia.test").unwrap()
    }

    fn version(&self) -> &'static str {
        "source-reader"
    }

    fn compile(
        &self,
        graph: &GraphDocument,
        context: &mut GraphCompileContext<'_>,
    ) -> Result<GraphCompileOutput, GraphCompileError> {
        let mut read = Vec::new();
        let mut next = subgraph(graph);
        while let Some(asset) = next {
            let source = context
                .graph(asset)
                .map_err(|error| GraphCompileError::new(error.to_string()))?;
            read.push(asset.to_string());
            next = subgraph(&source);
        }
        Ok(GraphCompileOutput::new(
            "acacia.test.read",
            read.join("\n").into_bytes(),
        ))
    }
}

fn subgraph(graph: &GraphDocument) -> Option<AssetId> {
    graph.settings.iter().find_map(|(key, value)| match value {
        GraphValue::Asset(value) if key.as_str() == SUBGRAPH_SETTING => Some(value.asset),
        _ => None,
    })
}

fn reader_importer() -> GraphImporter {
    let mut registry = GraphCompilerRegistry::new();
    registry.register(Arc::new(SourceReader)).unwrap();
    GraphImporter::new(registry)
}

/// A project of three Graphs, each naming the next as its subgraph.
struct Chain {
    temp: TempDir,
    asset_root: PathBuf,
    graphs: [(AssetKey, AssetId, PathBuf); 3],
}

impl Chain {
    fn new() -> Self {
        let temp = TempDir::new().unwrap();
        let asset_root = temp.path().join("assets");
        fs::create_dir_all(&asset_root).unwrap();
        let asset_root = asset_root.canonicalize().unwrap();
        let graph = |name: &str| {
            let key = AssetKey::project(format!("{name}.acaciadata")).unwrap();
            let id = key.deterministic_id();
            (key, id, asset_root.join(format!("{name}.acaciadata")))
        };
        let graphs = [graph("parent"), graph("middle"), graph("leaf")];
        for (index, (_, _, path)) in graphs.iter().enumerate() {
            let next = graphs.get(index + 1).map(|(_, id, _)| *id);
            fs::write(path, graph_source(&(index + 1).to_string(), next)).unwrap();
        }
        Self {
            temp,
            asset_root,
            graphs,
        }
    }

    fn analyze_request(&self) -> ImportAnalyzeRequest {
        let (key, id, path) = &self.graphs[0];
        ImportAnalyzeRequest::new(
            *id,
            key.clone(),
            path.to_string_lossy(),
            self.asset_root.to_string_lossy(),
            ImporterSettings::empty(),
            acacia_asset::ImportTarget::default(),
            self.graphs
                .iter()
                .map(|(key, id, _)| (key.clone(), *id))
                .collect::<BTreeMap<_, _>>(),
        )
        .unwrap()
    }

    /// The parent's execute request, with the inputs and dependencies of
    /// `analysis` and the source inputs `sources` of it.
    fn execute_request(&self, analysis: &ImportAnalysis, sources: &[usize]) -> ImportExecuteRequest {
        let (_, id, path) = &self.graphs[0];
        let base = acacia_import_test_support::requests::execute_request_for(
            *id,
            path.to_string_lossy(),
            self.temp.path().join("cache").to_string_lossy(),
            self.asset_root.to_string_lossy(),
            ImporterSettings::empty(),
            acacia_asset::ImportTarget::default(),
        );
        let source_inputs = sources
            .iter()
            .map(|index| {
                let (key, _, path) = &self.graphs[*index];
                ImportSourceInput::new(key.clone(), Some(hash_file(path).unwrap()), false).unwrap()
            })
            .collect();
        let dependencies = analysis
            .asset_dependencies()
            .iter()
            .map(|asset_id| {
                let references = analysis
                    .resolved_asset_references()
                    .iter()
                    .filter(|(_, resolved)| *resolved == asset_id)
                    .map(|(reference, _)| reference.clone())
                    .collect();
                ImportAssetDependency::new(*asset_id, None, references).unwrap()
            })
            .collect();
        let identity = ImportActionIdentity::new(
            base.identity().primary().clone(),
            source_inputs,
            dependencies,
            base.settings().clone(),
            base.target().clone(),
            base.importer().clone(),
        )
        .unwrap();
        ImportExecuteRequest::new(identity, base.source_path(), base.output_dir(), base.asset_root()).unwrap()
    }
}

/// A Graph source whose id repeats the digit `digit`, naming `subgraph`.
fn graph_source(digit: &str, subgraph: Option<AssetId>) -> String {
    let graph_id = format!(
        "{}-{}-4{}-8{}-{}",
        digit.repeat(8),
        digit.repeat(4),
        digit.repeat(3),
        digit.repeat(3),
        digit.repeat(12)
    );
    let mut source = format!(
        "type = \"Graph\"\nschema = \"{GRAPH_SCHEMA}\"\nformat_version = {GRAPH_FORMAT_VERSION}\n\
         graph_id = \"{graph_id}\"\ndomain = \"acacia.test\"\ndomain_version = 0\n"
    );
    if let Some(subgraph) = subgraph {
        source.push_str(&format!(
            "\n[settings.\"{SUBGRAPH_SETTING}\"]\nkind = \"asset\"\n\n\
             [settings.\"{SUBGRAPH_SETTING}\".value]\nasset = \"{subgraph}\"\n"
        ));
    }
    source
}

#[test]
fn analysis_declares_every_graph_source_the_compiler_reads_as_an_input() {
    let chain = Chain::new();
    let request = chain.analyze_request();

    let analysis = analyze_graph(&reader_importer(), &request).unwrap();
    analysis.validate_for(&request).unwrap();

    let [_, (middle_key, middle, middle_path), (leaf_key, leaf, leaf_path)] = &chain.graphs;
    let mut inputs = vec![middle_path.clone(), leaf_path.clone()];
    inputs.sort();
    assert_eq!(analysis.source_inputs(), inputs.as_slice());
    let mut dependencies = vec![*middle, *leaf];
    dependencies.sort_by_key(AssetId::value);
    assert_eq!(analysis.asset_dependencies(), dependencies.as_slice());
    assert_eq!(
        analysis.resolved_asset_references(),
        &BTreeMap::from([(middle_key.to_string(), *middle), (leaf_key.to_string(), *leaf),])
    );
}

#[test]
fn execution_reads_the_graph_sources_its_analysis_declared() {
    let chain = Chain::new();
    let analysis = analyze_graph(&reader_importer(), &chain.analyze_request()).unwrap();
    let context = chain.execute_request(&analysis, &[1, 2]);

    let result = import_graph(&reader_importer(), &context).unwrap();

    let [_, (_, middle, _), (_, leaf, _)] = &chain.graphs;
    assert_eq!(
        fs::read(&result.outputs[0].output_path).unwrap(),
        format!("{middle}\n{leaf}").into_bytes()
    );
}

#[test]
fn execution_refuses_to_read_a_graph_source_its_analysis_did_not_declare() {
    let chain = Chain::new();
    let analysis = analyze_graph(&reader_importer(), &chain.analyze_request()).unwrap();
    let context = chain.execute_request(&analysis, &[1]);

    let error = import_graph(&reader_importer(), &context)
        .expect_err("an undeclared Graph source must fail the import")
        .to_string();

    assert!(
        error.contains("read Graph sources not matching its analysis"),
        "{error}"
    );
    assert!(!Path::new(&context.output_path(context.asset_id())).exists());
}

#[test]
fn a_graph_source_outside_the_registry_is_not_read() {
    let chain = Chain::new();
    let (key, id, path) = &chain.graphs[0];
    let request = ImportAnalyzeRequest::new(
        *id,
        key.clone(),
        path.to_string_lossy(),
        chain.asset_root.to_string_lossy(),
        ImporterSettings::empty(),
        acacia_asset::ImportTarget::default(),
        BTreeMap::from([(key.clone(), *id)]),
    )
    .unwrap();

    let error = analyze_graph(&reader_importer(), &request)
        .expect_err("an unknown subgraph must fail analysis")
        .to_string();

    assert!(error.contains("not present in the project registry"), "{error}");
}
