#[derive(Clone, Debug, PartialEq, Eq)]
struct DependencyNodeObservation {
    name: &'static str,
    declared_dependencies: Vec<String>,
    state: HandleState,
    payload: Option<String>,
    failure: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct DependencyGraphObservation {
    nodes: Vec<DependencyNodeObservation>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DependencyGraphMismatch {
    NodeCount,
    NodeName { node: &'static str },
    DependencyTopology { node: &'static str },
    HandleState { node: &'static str },
    Payload { node: &'static str },
    FailureReason { node: &'static str },
}

fn dependency_test_server(
    catalog: &str,
    payloads: &[(AssetId, &[u8])],
) -> AssetServer {
    let mut provider = MemoryProvider::new();
    for (id, payload) in payloads {
        provider.insert(*id, payload.to_vec());
    }

    let mut server = AssetServer::new();
    server.register_loader(DepTextLoader);
    server.add_catalog(TomlCatalog::from_toml(catalog).expect("valid dependency catalog"));
    server.add_provider(provider);
    server
}

fn wait_for_dependency_graph(server: &AssetServer, parent: &Handle<TextAsset>) {
    let deadline = std::time::Instant::now() + core::time::Duration::from_secs(5);
    while matches!(
        parent.state(),
        HandleState::NotLoaded | HandleState::Loading
    ) {
        assert!(
            std::time::Instant::now() < deadline,
            "dependency graph did not reach a terminal parent state"
        );
        server.process_dependencies();
        std::thread::yield_now();
    }
    server.process_dependencies();
}

fn observe_dependency_node(
    server: &AssetServer,
    name: &'static str,
    id: AssetId,
    nodes: &[(&'static str, AssetId)],
) -> DependencyNodeObservation {
    let handle = server
        .get_handle::<TextAsset>(id)
        .unwrap_or_else(|| panic!("dependency node {name} was never started"));
    let mut declared_dependencies: Vec<_> = server
        .dependencies_of(id)
        .into_iter()
        .map(|dependency| {
            nodes
                .iter()
                .find_map(|(candidate_name, candidate_id)| {
                    (*candidate_id == dependency).then_some((*candidate_name).to_string())
                })
                .unwrap_or_else(|| format!("unknown:{dependency}"))
        })
        .collect();
    declared_dependencies.sort_unstable();
    DependencyNodeObservation {
        name,
        declared_dependencies,
        state: handle.state(),
        payload: handle.get().map(|asset| asset.content.clone()),
        failure: handle.error().map(|error| error.to_string()),
    }
}

fn observe_dependency_graph(
    server: &AssetServer,
    nodes: &[(&'static str, AssetId)],
) -> DependencyGraphObservation {
    DependencyGraphObservation {
        nodes: nodes
            .iter()
            .map(|(name, id)| observe_dependency_node(server, name, *id, nodes))
            .collect(),
    }
}

fn compare_dependency_graphs(
    expected: &DependencyGraphObservation,
    actual: &DependencyGraphObservation,
) -> Result<(), DependencyGraphMismatch> {
    if expected.nodes.len() != actual.nodes.len() {
        return Err(DependencyGraphMismatch::NodeCount);
    }
    for (expected_node, actual_node) in expected.nodes.iter().zip(&actual.nodes) {
        if expected_node.name != actual_node.name {
            return Err(DependencyGraphMismatch::NodeName {
                node: expected_node.name,
            });
        }
        if expected_node.declared_dependencies != actual_node.declared_dependencies {
            return Err(DependencyGraphMismatch::DependencyTopology {
                node: expected_node.name,
            });
        }
        if expected_node.state != actual_node.state {
            return Err(DependencyGraphMismatch::HandleState {
                node: expected_node.name,
            });
        }
        if expected_node.payload != actual_node.payload {
            return Err(DependencyGraphMismatch::Payload {
                node: expected_node.name,
            });
        }
        if expected_node.failure != actual_node.failure {
            return Err(DependencyGraphMismatch::FailureReason {
                node: expected_node.name,
            });
        }
    }
    Ok(())
}

#[test]
fn sync_and_async_dependency_success_have_identical_exact_completion() {
    let parent = AssetId::new();
    let left = AssetId::new();
    let right = AssetId::new();
    let leaf = AssetId::new();
    let parent_dependencies = [left, right];
    let leaf_dependency = [leaf];
    let entries = [
        (parent, "parent", parent_dependencies.as_slice()),
        (left, "left", leaf_dependency.as_slice()),
        (right, "right", leaf_dependency.as_slice()),
        (leaf, "leaf", &[][..]),
    ];
    let (catalog, _) = make_dep_catalog(&entries);
    let parent_bytes = format!("parent|{left},{right}");
    let left_bytes = format!("left|{leaf}");
    let right_bytes = format!("right|{leaf}");
    let payloads = [
        (parent, parent_bytes.as_bytes()),
        (left, left_bytes.as_bytes()),
        (right, right_bytes.as_bytes()),
        (leaf, b"leaf".as_slice()),
    ];
    let nodes = [
        ("parent", parent),
        ("left", left),
        ("right", right),
        ("leaf", leaf),
    ];

    let sync_server = dependency_test_server(&catalog, &payloads);
    let sync_parent =
        sync_server.load_from_bytes::<TextAsset>(parent, parent_bytes.as_bytes());
    wait_for_dependency_graph(&sync_server, &sync_parent);
    let sync_observation = observe_dependency_graph(&sync_server, &nodes);

    let async_server = dependency_test_server(&catalog, &payloads);
    let async_parent = async_server.load::<TextAsset>(parent);
    wait_for_dependency_graph(&async_server, &async_parent);
    let async_observation = observe_dependency_graph(&async_server, &nodes);

    let exact_expected = DependencyGraphObservation {
        nodes: vec![
            DependencyNodeObservation {
                name: "parent",
                declared_dependencies: vec!["left".to_string(), "right".to_string()],
                state: HandleState::Loaded,
                payload: Some("parent".to_string()),
                failure: None,
            },
            DependencyNodeObservation {
                name: "left",
                declared_dependencies: vec!["leaf".to_string()],
                state: HandleState::Loaded,
                payload: Some("left".to_string()),
                failure: None,
            },
            DependencyNodeObservation {
                name: "right",
                declared_dependencies: vec!["leaf".to_string()],
                state: HandleState::Loaded,
                payload: Some("right".to_string()),
                failure: None,
            },
            DependencyNodeObservation {
                name: "leaf",
                declared_dependencies: Vec::new(),
                state: HandleState::Loaded,
                payload: Some("leaf".to_string()),
                failure: None,
            },
        ],
    };
    compare_dependency_graphs(&exact_expected, &sync_observation)
        .expect("synchronous path must match the exact successful graph");
    compare_dependency_graphs(&exact_expected, &async_observation)
        .expect("asynchronous path must match the exact successful graph");
    compare_dependency_graphs(&sync_observation, &async_observation)
        .expect("sync and async successful dependency completion must agree");

    let mut known_bad = async_observation;
    known_bad.nodes[3].payload = Some("stale-leaf".to_string());
    assert_eq!(
        compare_dependency_graphs(&sync_observation, &known_bad),
        Err(DependencyGraphMismatch::Payload { node: "leaf" }),
        "the differential oracle must name the stale dependency payload"
    );
}

#[test]
fn sync_and_async_dependency_failure_have_identical_exact_reason() {
    let parent = AssetId::new();
    let missing_child = AssetId::new();
    let parent_dependencies = [missing_child];
    let entries = [
        (parent, "parent", parent_dependencies.as_slice()),
        (missing_child, "child", &[][..]),
    ];
    let (catalog, _) = make_dep_catalog(&entries);
    let parent_bytes = format!("parent|{missing_child}");
    let payloads = [(parent, parent_bytes.as_bytes())];
    let nodes = [("parent", parent), ("missing-child", missing_child)];

    let sync_server = dependency_test_server(&catalog, &payloads);
    let sync_parent =
        sync_server.load_from_bytes::<TextAsset>(parent, parent_bytes.as_bytes());
    wait_for_dependency_graph(&sync_server, &sync_parent);
    let sync_observation = observe_dependency_graph(&sync_server, &nodes);

    let async_server = dependency_test_server(&catalog, &payloads);
    let async_parent = async_server.load::<TextAsset>(parent);
    wait_for_dependency_graph(&async_server, &async_parent);
    let async_observation = observe_dependency_graph(&async_server, &nodes);

    let exact_expected = DependencyGraphObservation {
        nodes: vec![
            DependencyNodeObservation {
                name: "parent",
                declared_dependencies: vec!["missing-child".to_string()],
                state: HandleState::Failed,
                payload: None,
                failure: Some(if cfg!(feature = "async-loading") {
                    "provider error: dependency load failed or could not be started".to_string()
                } else {
                    format!(
                        "provider error: asset not found: asset {missing_child} not in memory"
                    )
                }),
            },
            DependencyNodeObservation {
                name: "missing-child",
                declared_dependencies: Vec::new(),
                state: HandleState::Failed,
                payload: None,
                failure: Some(format!(
                    "asset not found: asset {missing_child} not in memory"
                )),
            },
        ],
    };
    compare_dependency_graphs(&exact_expected, &sync_observation)
        .expect("synchronous path must retain the exact dependency failure");
    compare_dependency_graphs(&exact_expected, &async_observation)
        .expect("asynchronous path must retain the exact dependency failure");
    compare_dependency_graphs(&sync_observation, &async_observation)
        .expect("sync and async failed dependency completion must agree");

    let mut known_bad = async_observation;
    known_bad.nodes[0].failure = None;
    assert_eq!(
        compare_dependency_graphs(&sync_observation, &known_bad),
        Err(DependencyGraphMismatch::FailureReason { node: "parent" }),
        "the differential oracle must name the missing parent failure reason"
    );
}
