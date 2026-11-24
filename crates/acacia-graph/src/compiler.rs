use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use acacia_api_desc::{DescriptorKey, DescriptorRef};
use acacia_core::AssetId;

use crate::descriptor::validate_descriptor_ref;
use crate::{GraphDiagnostic, GraphDiagnostics, GraphDocument, GraphElementId};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct GraphTargetProfile {
    pub name: String,
    pub properties: BTreeMap<String, toml::Value>,
}

#[derive(Debug, thiserror::Error)]
pub enum GraphAssetResolveError {
    #[error("asset {asset} could not be resolved: {message}")]
    Unresolved { asset: AssetId, message: String },
}

pub trait GraphAssetResolver {
    fn resolve(&mut self, asset: AssetId, expected: Option<&DescriptorRef>) -> Result<AssetId, GraphAssetResolveError>;

    /// The authored source of the Graph asset `asset`, for a compiler that
    /// builds one graph out of another. A resolver with no access to Graph
    /// sources refuses every asset.
    fn graph(&mut self, asset: AssetId) -> Result<GraphDocument, GraphAssetResolveError> {
        Err(GraphAssetResolveError::Unresolved {
            asset,
            message: "this resolver reads no Graph sources".to_string(),
        })
    }
}

pub struct GraphCompileContext<'a> {
    target: &'a GraphTargetProfile,
    resolver: &'a mut dyn GraphAssetResolver,
    source_asset: Option<AssetId>,
    dependencies: HashSet<AssetId>,
    diagnostics: GraphDiagnostics,
}

impl<'a> GraphCompileContext<'a> {
    pub fn new(target: &'a GraphTargetProfile, resolver: &'a mut dyn GraphAssetResolver) -> Self {
        Self {
            target,
            resolver,
            source_asset: None,
            dependencies: HashSet::new(),
            diagnostics: GraphDiagnostics::new(),
        }
    }

    /// Names the asset the graph compiles into, so a compiler can address
    /// the subassets it publishes beside its primary output.
    pub fn with_source_asset(mut self, asset: AssetId) -> Self {
        self.source_asset = Some(asset);
        self
    }

    pub fn target(&self) -> &GraphTargetProfile {
        self.target
    }

    /// The asset the graph compiles into, when the caller named one.
    pub fn source_asset(&self) -> Option<AssetId> {
        self.source_asset
    }

    pub fn resolve_asset(
        &mut self,
        asset: AssetId,
        expected: Option<&DescriptorRef>,
    ) -> Result<AssetId, GraphAssetResolveError> {
        let resolved = self.resolver.resolve(asset, expected)?;
        self.dependencies.insert(resolved);
        Ok(resolved)
    }

    /// Reads the authored source of the Graph asset `asset` and records the
    /// asset as a dependency, so a change to that source recompiles this
    /// graph.
    pub fn graph(&mut self, asset: AssetId) -> Result<GraphDocument, GraphAssetResolveError> {
        let graph = self.resolver.graph(asset)?;
        self.dependencies.insert(asset);
        Ok(graph)
    }

    pub fn record_dependency(&mut self, asset: AssetId) {
        self.dependencies.insert(asset);
    }

    pub fn push_diagnostic(&mut self, diagnostic: GraphDiagnostic) {
        self.diagnostics.push(diagnostic);
    }

    pub fn dependencies(&self) -> impl Iterator<Item = AssetId> + '_ + use<'_> {
        self.dependencies.iter().copied()
    }

    pub fn diagnostics(&self) -> &GraphDiagnostics {
        &self.diagnostics
    }

    pub fn finish(self) -> (Vec<AssetId>, GraphDiagnostics) {
        let mut dependencies = self.dependencies.into_iter().collect::<Vec<_>>();
        dependencies.sort_by_key(AssetId::value);
        (dependencies, self.diagnostics)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphAuxiliaryOutput {
    pub name: String,
    pub type_name: String,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphCompileOutput {
    pub type_name: String,
    pub bytes: Vec<u8>,
    pub dependencies: Vec<AssetId>,
    pub debug_symbols: BTreeMap<GraphElementId, String>,
    pub auxiliary_outputs: Vec<GraphAuxiliaryOutput>,
}

impl GraphCompileOutput {
    pub fn new(type_name: impl Into<String>, bytes: Vec<u8>) -> Self {
        Self {
            type_name: type_name.into(),
            bytes,
            dependencies: Vec::new(),
            debug_symbols: BTreeMap::new(),
            auxiliary_outputs: Vec::new(),
        }
    }
}

#[derive(Debug, thiserror::Error)]
#[error("graph compilation failed: {message}")]
pub struct GraphCompileError {
    pub message: String,
    pub diagnostics: GraphDiagnostics,
}

impl GraphCompileError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            diagnostics: GraphDiagnostics::new(),
        }
    }
}

pub trait GraphCompiler: Send + Sync {
    fn domain(&self) -> DescriptorRef;
    fn version(&self) -> &'static str;

    fn compile(
        &self,
        graph: &GraphDocument,
        context: &mut GraphCompileContext<'_>,
    ) -> Result<GraphCompileOutput, GraphCompileError>;
}

#[derive(Debug, thiserror::Error)]
pub enum GraphCompilerRegistryError {
    #[error("invalid graph compiler domain: {0}")]
    InvalidDomain(#[from] acacia_api_desc::DescriptorError),
    #[error("graph compiler conflict for domain '{0}'")]
    Conflict(DescriptorKey),
}

#[derive(Clone, Default)]
pub struct GraphCompilerRegistry {
    compilers: HashMap<DescriptorKey, Arc<dyn GraphCompiler>>,
}

impl GraphCompilerRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, compiler: Arc<dyn GraphCompiler>) -> Result<(), GraphCompilerRegistryError> {
        let domain = compiler.domain();
        validate_descriptor_ref(&domain)?;
        if self.compilers.contains_key(&domain.key) {
            return Err(GraphCompilerRegistryError::Conflict(domain.key));
        }
        self.compilers.insert(domain.key, compiler);
        Ok(())
    }

    pub fn get(&self, domain: &DescriptorKey) -> Option<&Arc<dyn GraphCompiler>> {
        self.compilers.get(domain)
    }

    pub fn domains(&self) -> std::collections::BTreeSet<DescriptorKey> {
        self.compilers.keys().cloned().collect()
    }

    pub fn len(&self) -> usize {
        self.compilers.len()
    }

    pub fn is_empty(&self) -> bool {
        self.compilers.is_empty()
    }
}
