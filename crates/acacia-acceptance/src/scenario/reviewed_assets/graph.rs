use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use acacia_asset::{encode_asset_group_v1, AssetGroupCompressionV1};
use acacia_core::AssetId;
use acacia_loader::{
    AssetError, AssetLoader, AssetServer, Handle, HandleState, LoadContext, TextAsset, TomlCatalog,
};

use crate::{fixture::ConstructedWorkspace, AssetServerAdapter, ScenarioAdapterResources};

const PARENT_NAME: &str = "parent";
const LEFT_NAME: &str = "left";
const RIGHT_NAME: &str = "right";
const LEAF_NAME: &str = "leaf";

const PARENT_ID: &str = "01000000-0000-4000-8000-000000000001";
const LEFT_ID: &str = "01000000-0000-4000-8000-000000000002";
const RIGHT_ID: &str = "01000000-0000-4000-8000-000000000003";
const LEAF_ID: &str = "01000000-0000-4000-8000-000000000004";

#[derive(Clone, Debug, Eq, PartialEq)]
struct AssetNodeObservation {
    name: &'static str,
    declared_dependencies: Vec<&'static str>,
    state: HandleState,
    payload: Option<String>,
    failure: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct AssetGraphObservation {
    nodes: Vec<AssetNodeObservation>,
}

#[derive(Clone, Debug)]
pub(super) struct GraphResult {
    synchronous: AssetGraphObservation,
    asynchronous: AssetGraphObservation,
}

impl GraphResult {
    pub(super) fn validate_reviewed_projections(&self) -> Result<(), String> {
        let expected = exact_loaded_graph();
        if self.synchronous != expected {
            return Err(format!(
                "synchronous asset graph differs from review: actual={:?}, expected={expected:?}",
                self.synchronous
            ));
        }
        if self.asynchronous != expected {
            return Err(format!(
                "asynchronous asset graph differs from review: actual={:?}, expected={expected:?}",
                self.asynchronous
            ));
        }
        Ok(())
    }

    pub(super) fn validate_parity(&self) -> Result<(), String> {
        if self.synchronous != self.asynchronous {
            return Err(format!(
                "synchronous and asynchronous asset graphs differ: sync={:?}, async={:?}",
                self.synchronous, self.asynchronous
            ));
        }
        Ok(())
    }
}

struct DependencyGraph {
    parent: AssetId,
    nodes: [(&'static str, AssetId); 4],
    parent_bytes: Vec<u8>,
    catalog: String,
    group_bytes: Vec<u8>,
}

impl DependencyGraph {
    fn reviewed() -> Result<Self, String> {
        let parent = parse_id(PARENT_ID)?;
        let left = parse_id(LEFT_ID)?;
        let right = parse_id(RIGHT_ID)?;
        let leaf = parse_id(LEAF_ID)?;
        let parent_bytes = format!("{PARENT_NAME}|{left},{right}").into_bytes();
        let left_bytes = format!("{LEFT_NAME}|{leaf}").into_bytes();
        let right_bytes = format!("{RIGHT_NAME}|{leaf}").into_bytes();
        let leaf_bytes = LEAF_NAME.as_bytes().to_vec();
        let entries = [
            (
                parent,
                PARENT_NAME,
                parent_bytes.as_slice(),
                vec![left, right],
            ),
            (left, LEFT_NAME, left_bytes.as_slice(), vec![leaf]),
            (right, RIGHT_NAME, right_bytes.as_slice(), vec![leaf]),
            (leaf, LEAF_NAME, leaf_bytes.as_slice(), Vec::new()),
        ];
        let encoded = encode_asset_group_v1(
            AssetGroupCompressionV1::None,
            &entries
                .iter()
                .map(|(id, _, bytes, _)| (*id, *bytes))
                .collect::<Vec<_>>(),
        )
        .map_err(|error| format!("encode reviewed asset group: {error}"))?;
        let mut catalog = String::from(
            "schema = 1\n\n[[groups]]\nid = 1\nfile = \"group.bin\"\ncompression = \"none\"\n\n",
        );
        for ((id, name, bytes, dependencies), record) in entries.into_iter().zip(encoded.records())
        {
            let dependencies = dependencies
                .iter()
                .map(|dependency| format!("\"{dependency}\""))
                .collect::<Vec<_>>()
                .join(", ");
            catalog.push_str(&format!(
                "[[entries]]\nasset_id = \"{id}\"\ntype_name = \"TextAsset\"\ncontent_group = 1\noffset = {offset}\ncompressed_size = {compressed_size}\nuncompressed_size = {length}\nkeys = [\"project://assets/{name}.txt\"]\ndependencies = [{dependencies}]\n\n",
                offset = record.offset,
                compressed_size = record.compressed_size,
                length = bytes.len(),
            ));
        }
        Ok(Self {
            parent,
            nodes: [
                (PARENT_NAME, parent),
                (LEFT_NAME, left),
                (RIGHT_NAME, right),
                (LEAF_NAME, leaf),
            ],
            parent_bytes,
            catalog,
            group_bytes: encoded.into_bytes(),
        })
    }

    fn configure(
        &self,
        adapter: &AssetServerAdapter,
        filesystem_root: &std::path::Path,
    ) -> Result<(), String> {
        std::fs::write(filesystem_root.join("group.bin"), &self.group_bytes)
            .map_err(|error| format!("write reviewed asset group: {error}"))?;
        let mut server = adapter.server_mut()?;
        server.register_loader(DependencyTextLoader);
        server.add_catalog(
            TomlCatalog::from_toml(&self.catalog)
                .map_err(|error| format!("parse reviewed asset catalog: {error}"))?,
        );
        Ok(())
    }
}

pub(super) fn prepare(adapter: &AssetServerAdapter) -> Result<(), String> {
    let graph = DependencyGraph::reviewed()?;
    graph.configure(adapter, adapter.installation().filesystem_root())
}

pub(super) fn execute(adapter: &AssetServerAdapter) -> Result<GraphResult, String> {
    let graph = DependencyGraph::reviewed()?;
    let synchronous = {
        let server = adapter.server()?;
        let parent =
            server.load_from_bytes::<TextAsset>(graph.parent, graph.parent_bytes.as_slice());
        wait_for_graph(&server, &parent, &graph.nodes)?;
        observe_graph(&server, &graph.nodes)?
    };
    let primary_root = adapter.installation().filesystem_root().to_owned();
    let (secondary_root, asynchronous) = with_independent_asset_server(|adapter| {
        graph.configure(adapter, adapter.installation().filesystem_root())?;
        let server = adapter.server()?;
        let parent = server.load::<TextAsset>(graph.parent);
        wait_for_graph(&server, &parent, &graph.nodes)?;
        observe_graph(&server, &graph.nodes)
    })?;
    if primary_root == secondary_root {
        return Err("asset parity reused one scenario workspace".to_owned());
    }
    Ok(GraphResult {
        synchronous,
        asynchronous,
    })
}

fn with_independent_asset_server<T>(
    operation: impl FnOnce(&AssetServerAdapter) -> Result<T, String>,
) -> Result<(std::path::PathBuf, T), String> {
    let workspace = ConstructedWorkspace::create().map_err(|error| error.to_string())?;
    let root = workspace.working_root().to_owned();
    let mut resources = ScenarioAdapterResources::default();
    let adapter = AssetServerAdapter::install(&root, &mut resources)?;
    let execution = operation(&adapter);
    drop(adapter);
    let close = resources.close_all();
    if !close.failures.is_empty() {
        std::mem::forget(workspace);
        return Err(format!(
            "independent asset server close failed: {:?}",
            close.failures
        ));
    }
    let removal = workspace.remove().map_err(|error| error.to_string());
    match (execution, removal) {
        (Ok(value), Ok(())) => Ok((root, value)),
        (Err(error), Ok(())) | (Ok(_), Err(error)) => Err(error),
        (Err(execution), Err(removal)) => Err(format!(
            "independent asset execution failed: {execution}; workspace removal failed: {removal}"
        )),
    }
}

fn wait_for_graph(
    server: &AssetServer,
    parent: &Handle<TextAsset>,
    nodes: &[(&'static str, AssetId)],
) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        server.process_dependencies();
        let parent_terminal = !matches!(
            parent.state(),
            HandleState::NotLoaded | HandleState::Loading
        );
        let graph_terminal = nodes.iter().all(|(_, id)| {
            server.get_handle::<TextAsset>(*id).is_some_and(|handle| {
                !matches!(
                    handle.state(),
                    HandleState::NotLoaded | HandleState::Loading
                )
            })
        });
        if parent_terminal && graph_terminal {
            return Ok(());
        }
        if Instant::now() >= deadline {
            let states = nodes
                .iter()
                .map(|(name, id)| {
                    server.get_handle::<TextAsset>(*id).map_or_else(
                        || format!("{name}=missing"),
                        |handle| {
                            format!(
                                "{name}={:?}:{:?}",
                                handle.state(),
                                handle.error().map(|error| error.to_string())
                            )
                        },
                    )
                })
                .collect::<Vec<_>>()
                .join(", ");
            return Err(format!(
                "reviewed asset graph did not reach a terminal state; parent={:?}:{:?}; {states}",
                parent.state(),
                parent.error().map(|error| error.to_string())
            ));
        }
        std::thread::yield_now();
    }
}

fn observe_graph(
    server: &AssetServer,
    nodes: &[(&'static str, AssetId)],
) -> Result<AssetGraphObservation, String> {
    let names = nodes
        .iter()
        .map(|(name, id)| (*id, *name))
        .collect::<HashMap<_, _>>();
    let nodes = nodes
        .iter()
        .map(|(name, id)| {
            let handle = server
                .get_handle::<TextAsset>(*id)
                .ok_or_else(|| format!("asset node `{name}` was never started"))?;
            let mut declared_dependencies = server
                .dependencies_of(*id)
                .into_iter()
                .map(|dependency| {
                    names
                        .get(&dependency)
                        .copied()
                        .ok_or_else(|| format!("unknown dependency `{dependency}`"))
                })
                .collect::<Result<Vec<_>, _>>()?;
            declared_dependencies.sort_unstable();
            Ok(AssetNodeObservation {
                name,
                declared_dependencies,
                state: handle.state(),
                payload: handle.get().map(|asset| asset.text.clone()),
                failure: handle.error().map(|error| error.to_string()),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(AssetGraphObservation { nodes })
}

fn exact_loaded_graph() -> AssetGraphObservation {
    AssetGraphObservation {
        nodes: vec![
            loaded_node(PARENT_NAME, vec![LEFT_NAME, RIGHT_NAME]),
            loaded_node(LEFT_NAME, vec![LEAF_NAME]),
            loaded_node(RIGHT_NAME, vec![LEAF_NAME]),
            loaded_node(LEAF_NAME, Vec::new()),
        ],
    }
}

fn loaded_node(
    name: &'static str,
    declared_dependencies: Vec<&'static str>,
) -> AssetNodeObservation {
    AssetNodeObservation {
        name,
        declared_dependencies,
        state: HandleState::Loaded,
        payload: Some(name.to_owned()),
        failure: None,
    }
}

fn parse_id(value: &str) -> Result<AssetId, String> {
    value
        .parse()
        .map_err(|error| format!("parse reviewed graph asset ID `{value}`: {error}"))
}

struct DependencyTextLoader;

impl AssetLoader for DependencyTextLoader {
    type Asset = TextAsset;

    fn load(&self, bytes: &[u8], context: &mut LoadContext) -> Result<TextAsset, AssetError> {
        let decoded = std::str::from_utf8(bytes)
            .map_err(|error| AssetError::Deserialize(error.to_string()))?;
        let (payload, dependencies) = decoded
            .split_once('|')
            .map_or((decoded, ""), |(payload, dependencies)| {
                (payload, dependencies)
            });
        for dependency in dependencies.split(',').filter(|value| !value.is_empty()) {
            context.add_dependency(
                dependency
                    .parse::<AssetId>()
                    .map_err(|error| AssetError::Deserialize(error.to_string()))?,
            );
        }
        Ok(TextAsset {
            text: payload.to_owned(),
        })
    }

    fn extensions(&self) -> &[&str] {
        &["txt"]
    }
}
