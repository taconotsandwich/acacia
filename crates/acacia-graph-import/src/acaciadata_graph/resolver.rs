//! What a Graph compiler may read while a Graph source imports: the ids of
//! the project's assets, and the authored sources of the Graphs it builds
//! on. Every source it reads is an input of the import, so an edit to one
//! imports the reading Graph again.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use acacia_asset::{AssetKey, ImportAnalyzeRequest, ImportExecuteRequest};
use acacia_core::AssetId;
use acacia_graph::{DescriptorRef, GraphAssetResolveError, GraphAssetResolver, GraphDocument, GraphSourceDocument};

/// A Graph source a compiler read: the asset it is and the file it was
/// read from.
pub(super) struct GraphSourceRead {
    pub(super) asset: AssetId,
    pub(super) path: PathBuf,
}

pub(super) struct ImportGraphAssetResolver {
    source_asset: AssetId,
    known_assets: HashSet<AssetId>,
    asset_root: PathBuf,
    source_keys: HashMap<AssetId, AssetKey>,
    sources_read: BTreeMap<AssetKey, GraphSourceRead>,
}

impl ImportGraphAssetResolver {
    /// Resolves against every asset of the project, as analysis sees it.
    pub(super) fn for_analysis(request: &ImportAnalyzeRequest) -> Self {
        let ids_by_key = request.asset_ids_by_key();
        Self::new(
            request.asset_id(),
            ids_by_key.values().copied().collect(),
            request.asset_root(),
            ids_by_key
                .iter()
                .filter(|(key, _)| project_source(key))
                .map(|(key, id)| (*id, key.clone())),
        )
    }

    /// Resolves against the dependencies analysis declared, and reads only
    /// the sources analysis resolved by key.
    pub(super) fn for_execution(request: &ImportExecuteRequest) -> Self {
        let dependencies = request.asset_dependencies();
        Self::new(
            request.asset_id(),
            dependencies
                .iter()
                .map(acacia_asset::ImportAssetDependency::asset_id)
                .collect(),
            request.asset_root(),
            dependencies.iter().flat_map(|dependency| {
                dependency.references().iter().filter_map(|reference| {
                    let key = AssetKey::parse(reference.as_str()).ok()?;
                    project_source(&key).then_some((dependency.asset_id(), key))
                })
            }),
        )
    }

    fn new(
        source_asset: AssetId,
        known_assets: HashSet<AssetId>,
        asset_root: &str,
        source_keys: impl IntoIterator<Item = (AssetId, AssetKey)>,
    ) -> Self {
        Self {
            source_asset,
            known_assets,
            asset_root: PathBuf::from(asset_root),
            source_keys: source_keys.into_iter().collect(),
            sources_read: BTreeMap::new(),
        }
    }

    pub(super) fn known_assets(&self) -> &HashSet<AssetId> {
        &self.known_assets
    }

    /// The Graph sources the compiler read, by key.
    pub(super) fn into_sources_read(self) -> BTreeMap<AssetKey, GraphSourceRead> {
        self.sources_read
    }

    fn check(&self, asset: AssetId) -> Result<(), GraphAssetResolveError> {
        let refuse = |message: &str| {
            Err(GraphAssetResolveError::Unresolved {
                asset,
                message: message.to_owned(),
            })
        };
        if asset == AssetId::NIL {
            return refuse("the nil asset id is not a valid dependency");
        }
        if asset == self.source_asset {
            return refuse("a Graph cannot depend on its own authored source");
        }
        if !self.known_assets.contains(&asset) {
            return refuse("the asset id is not present in the project registry");
        }
        Ok(())
    }
}

impl GraphAssetResolver for ImportGraphAssetResolver {
    fn resolve(
        &mut self,
        asset: AssetId,
        _expected: Option<&DescriptorRef>,
    ) -> Result<AssetId, GraphAssetResolveError> {
        self.check(asset)?;
        Ok(asset)
    }

    fn graph(&mut self, asset: AssetId) -> Result<GraphDocument, GraphAssetResolveError> {
        self.check(asset)?;
        let unresolved = |message: String| GraphAssetResolveError::Unresolved { asset, message };
        let key = self
            .source_keys
            .get(&asset)
            .ok_or_else(|| unresolved("the asset is not a project source".to_owned()))?;
        let path = source_path(&self.asset_root, key)
            .ok_or_else(|| unresolved(format!("'{key}' is not below the project's assets")))?;
        let text =
            fs::read_to_string(&path).map_err(|error| unresolved(format!("'{key}' could not be read: {error}")))?;
        let source = GraphSourceDocument::parse_str(&text)
            .map_err(|error| unresolved(format!("'{key}' is not a Graph source: {error}")))?;
        self.sources_read.insert(key.clone(), GraphSourceRead { asset, path });
        Ok(source.into_graph())
    }
}

/// Whether `key` names a whole source file of the project.
fn project_source(key: &AssetKey) -> bool {
    key.scheme() == "project" && key.fragment().is_none()
}

/// The file under `asset_root` that the project key `key` names.
fn source_path(asset_root: &Path, key: &AssetKey) -> Option<PathBuf> {
    let relative = key.path_without_scheme().strip_prefix("assets/")?;
    Some(asset_root.join(relative))
}
