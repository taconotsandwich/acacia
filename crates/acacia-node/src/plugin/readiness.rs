use std::collections::{HashMap, HashSet};

use acacia_core::AssetId;
use acacia_core::AssetState;
use acacia_ecs::{Resource, World};
use acacia_loader::{AssetServer, UntypedHandle};

use crate::{NodeComponentRegistry, NodeError, NodeFile};

type Collector = fn(&World, &NodeFile, &NodeComponentRegistry, &[AssetId]) -> Vec<String>;

/// Engine package metadata used by the scene activation barrier. This does not
/// execute gameplay callbacks or change explicitly requested asynchronous loads.
///
/// Each collector names the assets a scene waits on, and the barrier loads them
/// through the asset server. A collector names only assets the asset server
/// owns: a scene never waits on a data asset, whose one owner is the data store
/// that reads it at boot.
#[doc(hidden)]
#[derive(Default)]
pub struct SceneAssetReferences {
    collectors: Vec<Collector>,
    reported: HashSet<String>,
}

impl Resource for SceneAssetReferences {}

impl SceneAssetReferences {
    pub fn register(world: &mut World, collector: Collector) {
        if world.get_resource::<Self>().is_none() {
            world.insert_resource(Self::default());
        }
        let mut sources = world.resource_mut::<Self>();
        if !sources
            .collectors
            .iter()
            .any(|existing| core::ptr::fn_addr_eq(*existing, collector))
        {
            sources.collectors.push(collector);
        }
    }

    pub fn was_reported(world: &World, key: &str) -> bool {
        world
            .get_resource::<Self>()
            .is_some_and(|sources| sources.reported.contains(key))
    }
}

#[derive(PartialEq, Eq)]
struct DiscoveryInputs {
    files: usize,
    collectors: usize,
    assets: Vec<(AssetId, AssetState)>,
}

pub(crate) struct SceneAssets {
    files: Vec<NodeFile>,
    node_assets: HashSet<AssetId>,
    requests: Vec<String>,
    seen: HashSet<String>,
    handles: HashMap<AssetId, UntypedHandle>,
    ids: Vec<AssetId>,
    last_ready: bool,
    waiting: bool,
    collected_inputs: Option<DiscoveryInputs>,
    dependency_states: HashMap<AssetId, AssetState>,
}

impl SceneAssets {
    pub(crate) fn new(world: &World, registry: &NodeComponentRegistry, file: &NodeFile) -> Result<Self, NodeError> {
        Self::with_references(world, registry, file).map(|(_, assets)| assets)
    }

    /// The ids the components of `file` name, and the assets it waits on.
    pub(crate) fn with_references(
        world: &World,
        registry: &NodeComponentRegistry,
        file: &NodeFile,
    ) -> Result<(Vec<AssetId>, Self), NodeError> {
        let mut file = file.clone();
        crate::policy::apply_node_load_policy(world, registry, &mut file)?;
        let references = super::lifecycle::collect_node_asset_refs(registry, &file)?;
        let requests = references.iter().map(AssetId::to_string).collect();
        let assets = Self {
            files: vec![file],
            node_assets: HashSet::new(),
            requests,
            seen: HashSet::new(),
            handles: HashMap::new(),
            ids: Vec::new(),
            last_ready: false,
            waiting: false,
            collected_inputs: None,
            dependency_states: HashMap::new(),
        };
        Ok((references, assets))
    }

    /// Discover dependencies until settled or awaiting asset completion.
    pub(crate) fn poll(&mut self, world: &mut World, registry: &NodeComponentRegistry) -> bool {
        loop {
            if self.discover(world, registry) {
                return true;
            }
            if self.waiting {
                return false;
            }
        }
    }

    fn discover(&mut self, world: &mut World, registry: &NodeComponentRegistry) -> bool {
        if let Some(server) = world.get_resource::<AssetServer>() {
            server.process_dependencies();
            for &id in &self.ids {
                if self.node_assets.contains(&id) {
                    continue;
                }
                if let Some(node) = server
                    .get_handle::<crate::NodeAsset>(id)
                    .and_then(|handle| handle.get())
                {
                    self.node_assets.insert(id);
                    // The UI package's collector names what a UI document uses.
                    if node.0.is_ui_document() {
                        continue;
                    }
                    let mut file = node.0.clone();
                    if let Err(error) = crate::policy::apply_node_load_policy(world, registry, &mut file) {
                        tracing::error!("node asset '{id}' cannot be used: {error}");
                        continue;
                    }
                    match super::lifecycle::collect_node_asset_refs(registry, &file) {
                        Ok(ids) => self.requests.extend(ids.into_iter().map(|id| id.to_string())),
                        Err(error) => {
                            tracing::error!("node asset '{id}' references cannot be read: {error}")
                        }
                    }
                    self.files.push(file);
                }
            }
        }
        let collectors = world
            .get_resource::<SceneAssetReferences>()
            .map(|sources| sources.collectors.clone())
            .unwrap_or_default();
        let inputs = DiscoveryInputs {
            files: self.files.len(),
            collectors: collectors.len(),
            assets: self.ids.iter().map(|&id| (id, self.asset_state(id))).collect(),
        };
        // Package metadata and decoded assets are unchanged while workers load.
        // Collect again when a file, collector or asset state becomes available.
        let inputs_changed = self.collected_inputs.as_ref() != Some(&inputs);
        // A loaded value can be republished without a handle-state change.
        // Re-read metadata on confirmation before allowing scene activation.
        if inputs_changed || self.last_ready {
            for collector in collectors {
                for file in &self.files {
                    self.requests.extend(collector(world, file, registry, &self.ids));
                }
            }
            self.collected_inputs = Some(inputs);
        }
        let mut errors = Vec::new();
        let mut changed = false;
        let mut pending = false;
        if let Some(server) = world.get_resource::<AssetServer>() {
            for &id in &self.ids {
                let state = self.asset_state(id);
                if self.dependency_states.insert(id, state) == Some(state) && !self.last_ready {
                    continue;
                }
                // Catalog edges are available immediately. Decode-time edges
                // are also complete once the parent settles; the server loads
                // them independently while that parent is still pending.
                self.requests
                    .extend(server.dependencies_of(id).into_iter().map(|id| id.to_string()));
            }
            while let Some(reference) = self.requests.pop() {
                if reference.is_empty() || reference == AssetId::NIL.to_string() || !self.seen.insert(reference.clone())
                {
                    continue;
                }
                changed = true;
                let id = reference
                    .parse::<AssetId>()
                    .ok()
                    .or_else(|| server.key_to_id(&reference));
                let result = match id {
                    Some(id) => server.load_by_id_untyped(id),
                    None => server.load_by_key_untyped(&reference),
                };
                if let Some(id) = id
                    && !self.ids.contains(&id)
                {
                    self.ids.push(id);
                }
                match result {
                    Ok(handle) => {
                        self.handles.insert(handle.id(), handle);
                    }
                    Err(error) => match id.and_then(|id| server.get_untyped_handle(id)) {
                        Some(handle) => {
                            self.handles.insert(handle.id(), handle);
                        }
                        _ => {
                            if let Some(id) = id {
                                server.report_failure_once(id, Some(&error));
                            } else {
                                errors.push((reference, error.to_string()));
                            }
                        }
                    },
                }
            }
            for (&id, handle) in &self.handles {
                match handle.state() {
                    AssetState::Loaded => {}
                    AssetState::Failed => match handle.error() {
                        Some(error) => server.report_failure_once(id, Some(&error)),
                        // Failed is published before its diagnostic by the
                        // loading worker. Report that error before activation.
                        None => pending = true,
                    },
                    AssetState::Missing => server.report_failure_once(id, None),
                    AssetState::NotLoaded | AssetState::Loading => pending = true,
                }
            }
        }
        if !errors.is_empty() {
            if world.get_resource::<SceneAssetReferences>().is_none() {
                world.insert_resource(SceneAssetReferences::default());
            }
            let mut sources = world.resource_mut::<SceneAssetReferences>();
            for (reference, error) in errors {
                if sources.reported.insert(reference.clone()) {
                    tracing::error!("scene asset '{reference}' failed to load: {error}");
                }
            }
        }
        // Yield when discovery stops making progress and a reference remains
        // unsettled. Propagate synchronous completions through the closure in
        // this poll.
        self.waiting = pending && !changed && !inputs_changed;
        let ready = !changed && !pending;
        let settled = ready && (self.last_ready || self.ids.is_empty());
        self.last_ready = ready;
        settled
    }

    fn asset_state(&self, id: AssetId) -> AssetState {
        self.handles.get(&id).map_or(AssetState::Missing, UntypedHandle::state)
    }

    pub(crate) fn wait(mut self, world: &mut World, registry: &NodeComponentRegistry) {
        while !self.poll(world, registry) {
            #[cfg(not(target_arch = "wasm32"))]
            std::thread::sleep(core::time::Duration::from_millis(1));
        }
    }
}
