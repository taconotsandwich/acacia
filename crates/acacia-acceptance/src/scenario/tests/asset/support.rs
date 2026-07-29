use std::{
    collections::HashMap,
    str::FromStr as _,
    time::{Duration, Instant},
};

use acacia_asset::{encode_asset_group_v1, AssetGroupCompressionV1};
use acacia_core::AssetId;
use acacia_loader::{
    AssetError, AssetLoader, AssetServer, HandleState, LoadContext, TextAsset, TomlCatalog,
};

pub(super) const PARENT_NAME: &str = "parent";
pub(super) const LEFT_NAME: &str = "left";
pub(super) const RIGHT_NAME: &str = "right";
pub(super) const LEAF_NAME: &str = "leaf";

const PARENT_ID: &str = "01000000-0000-4000-8000-000000000001";
const LEFT_ID: &str = "01000000-0000-4000-8000-000000000002";
const RIGHT_ID: &str = "01000000-0000-4000-8000-000000000003";
const LEAF_ID: &str = "01000000-0000-4000-8000-000000000004";

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct AssetNodeObservation {
    pub name: &'static str,
    pub declared_dependencies: Vec<&'static str>,
    pub state: HandleState,
    pub payload: Option<String>,
    pub failure: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct AssetGraphObservation {
    pub nodes: Vec<AssetNodeObservation>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum AssetGraphMismatch {
    NodeCount,
    NodeName(&'static str),
    DependencyTopology(&'static str),
    HandleState(&'static str),
    Payload(&'static str),
    Failure(&'static str),
}

pub(super) struct DependencyGraphFixture {
    pub parent: AssetId,
    pub nodes: [(&'static str, AssetId); 4],
    pub parent_bytes: Vec<u8>,
    catalog: String,
    group_bytes: Vec<u8>,
}

impl DependencyGraphFixture {
    pub fn reviewed() -> Self {
        let parent = parse_id(PARENT_ID);
        let left = parse_id(LEFT_ID);
        let right = parse_id(RIGHT_ID);
        let leaf = parse_id(LEAF_ID);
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
        let mut catalog = String::from(
            "schema = 1\n\n[[groups]]\nid = 1\nfile = \"group.bin\"\ncompression = \"none\"\n\n",
        );
        let encoded = encode_asset_group_v1(
            AssetGroupCompressionV1::None,
            &entries
                .iter()
                .map(|(id, _, bytes, _)| (*id, *bytes))
                .collect::<Vec<_>>(),
        )
        .unwrap();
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
        Self {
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
        }
    }

    pub fn configure(&self, server: &mut AssetServer, filesystem_root: &std::path::Path) {
        std::fs::write(filesystem_root.join("group.bin"), &self.group_bytes).unwrap();
        server.register_loader(DependencyTextLoader);
        server.add_catalog(TomlCatalog::from_toml(&self.catalog).unwrap());
    }
}

pub(super) fn wait_for_graph(
    server: &AssetServer,
    parent: &acacia_loader::Handle<TextAsset>,
    nodes: &[(&'static str, AssetId)],
) {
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
            break;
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
            panic!(
                "reviewed asset graph did not reach a terminal state; parent={:?}:{:?}; {states}",
                parent.state(),
                parent.error().map(|error| error.to_string())
            );
        }
        std::thread::yield_now();
    }
}

pub(super) fn observe_graph(
    server: &AssetServer,
    nodes: &[(&'static str, AssetId)],
) -> AssetGraphObservation {
    let names = nodes
        .iter()
        .map(|(name, id)| (*id, *name))
        .collect::<HashMap<_, _>>();
    AssetGraphObservation {
        nodes: nodes
            .iter()
            .map(|(name, id)| {
                let handle = server
                    .get_handle::<TextAsset>(*id)
                    .unwrap_or_else(|| panic!("asset node `{name}` was never started"));
                let mut declared_dependencies = server
                    .dependencies_of(*id)
                    .into_iter()
                    .map(|dependency| {
                        names
                            .get(&dependency)
                            .copied()
                            .unwrap_or_else(|| panic!("unknown dependency `{dependency}`"))
                    })
                    .collect::<Vec<_>>();
                declared_dependencies.sort_unstable();
                AssetNodeObservation {
                    name,
                    declared_dependencies,
                    state: handle.state(),
                    payload: handle.get().map(|asset| asset.text.clone()),
                    failure: handle.error().map(|error| error.to_string()),
                }
            })
            .collect(),
    }
}

pub(super) fn compare_graphs(
    expected: &AssetGraphObservation,
    actual: &AssetGraphObservation,
) -> Result<(), AssetGraphMismatch> {
    if expected.nodes.len() != actual.nodes.len() {
        return Err(AssetGraphMismatch::NodeCount);
    }
    for (expected, actual) in expected.nodes.iter().zip(&actual.nodes) {
        if expected.name != actual.name {
            return Err(AssetGraphMismatch::NodeName(expected.name));
        }
        if expected.declared_dependencies != actual.declared_dependencies {
            return Err(AssetGraphMismatch::DependencyTopology(expected.name));
        }
        if expected.state != actual.state {
            return Err(AssetGraphMismatch::HandleState(expected.name));
        }
        if expected.payload != actual.payload {
            return Err(AssetGraphMismatch::Payload(expected.name));
        }
        if expected.failure != actual.failure {
            return Err(AssetGraphMismatch::Failure(expected.name));
        }
    }
    Ok(())
}

pub(super) fn exact_loaded_graph() -> AssetGraphObservation {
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

fn parse_id(value: &str) -> AssetId {
    AssetId::from_str(value).unwrap()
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
                AssetId::from_str(dependency)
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
