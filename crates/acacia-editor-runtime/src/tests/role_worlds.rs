//! A game in Play loads what a build of its role would hold: no node of the
//! other role and no component its role leaves out, in the world it starts in,
//! in the instances that world places and in every file it loads later.

use acacia_binary::{Table, Value};
use acacia_core::ComponentTypeId;
use acacia_node::{
    NodeComponentDescriptor, NodeData, NodeError, NodeHeader, NodeRole, NodeSettings, UnloadedComponent,
    load_node_file_into_world, stable_component_payload, write_node_file,
};

use super::*;

const PROBE: &str = "PackageProbe";

/// A component of an engine package that no program of these tests links.
fn package_component() -> NodeComponentDescriptor {
    NodeComponentDescriptor::new(
        PROBE,
        ComponentTypeId::of::<NodeRole>(),
        Arc::new(|_, _, _| Ok(())),
        Vec::new(),
    )
}

fn node(name: &str, parent: Option<&NodeData>) -> NodeData {
    let mut node = NodeData::general(Uuid::new_v4(), name);
    node.parent = parent.map(|parent| parent.id);
    node
}

/// `node` with the component `name` as the editor stores it: by its name.
fn with_component(mut node: NodeData, name: &str, fields: Table) -> NodeData {
    node.components.insert(name.to_owned(), Value::Table(fields));
    node
}

fn only_in(node: NodeData, role: &str) -> NodeData {
    let fields = Table::from([("role".to_owned(), Value::String(role.to_owned()))]);
    with_component(node, "NodeRole", fields)
}

fn file(nodes: Vec<NodeData>) -> NodeFile {
    NodeFile {
        header: NodeHeader {
            id: Uuid::new_v4(),
            name: "Roles".to_owned(),
            format_version: acacia_node::NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        },
        nodes,
    }
}

/// A shared root `<prefix>` over a node of each role, each with a child.
fn nodes_of_both_roles(prefix: &str) -> Vec<NodeData> {
    let root = node(prefix, None);
    let client = only_in(node(&format!("{prefix}Camera"), Some(&root)), "client");
    let server = only_in(node(&format!("{prefix}Rules"), Some(&root)), "server");
    let listener = node(&format!("{prefix}Listener"), Some(&client));
    let spawner = node(&format!("{prefix}Spawner"), Some(&server));
    vec![root, client, server, listener, spawner]
}

/// A node of the client over one of the server, which no game could hold.
fn conflicting_nodes(prefix: &str) -> Vec<NodeData> {
    let client = only_in(node(&format!("{prefix}Camera"), None), "client");
    let server = only_in(node(&format!("{prefix}Rules"), Some(&client)), "server");
    vec![client, server]
}

fn conflict(prefix: &str) -> String {
    format!(
        "node '{prefix}Rules' is only in the server, but node '{prefix}Camera' above it is only in the client with \
         all its children"
    )
}

/// The node `name` that places the asset it is named after, which holds
/// `nodes`.
fn placed(project: &Path, name: &str, nodes: Vec<NodeData>) -> NodeData {
    let asset = format!("assets/{name}.acacia");
    std::fs::create_dir_all(project.join("assets")).unwrap();
    write_node_file(&project.join(&asset), &file(nodes)).unwrap();
    let mut placed = node(name, None);
    placed.instance = Some(asset.into());
    placed
}

fn enter(
    role: RuntimeRole,
    project: &Path,
    world: &NodeFile,
    unloaded: &[UnloadedComponent],
) -> Result<RuntimePlayBackend, String> {
    let mut backend = match role {
        RuntimeRole::Client => RuntimePlayBackend::new(&[]),
        RuntimeRole::Server => RuntimePlayBackend::new_server(&["acacia-core"]),
    };
    let entered = backend.enter(PlaySessionStart {
        unloaded_components: unloaded,
        ..PlaySessionStart::new(world, project)
    });
    match entered {
        Ok(_) => Ok(backend),
        Err(error) => {
            assert!(!backend.is_active());
            Err(error.to_string())
        }
    }
}

fn refusal(project: &Path, world: &NodeFile, unloaded: &[UnloadedComponent]) -> String {
    match enter(RuntimeRole::Client, project, world, unloaded) {
        Ok(_) => panic!("Play must refuse the world"),
        Err(error) => error,
    }
}

/// The names of the running nodes, sorted.
fn running(backend: &RuntimePlayBackend) -> Vec<String> {
    let mut names: Vec<String> = backend
        .snapshot()
        .unwrap()
        .nodes
        .iter()
        .map(|node| node.name.to_string())
        .collect();
    names.sort();
    names
}

/// The nodes a game of `role` holds of [`nodes_of_both_roles`], sorted.
fn held(prefix: &str, role: RuntimeRole) -> [String; 3] {
    let [own, child] = match role {
        RuntimeRole::Client => ["Camera", "Listener"],
        RuntimeRole::Server => ["Rules", "Spawner"],
    };
    ["", own, child].map(|name| format!("{prefix}{name}"))
}

#[test]
fn a_game_starts_without_the_nodes_and_components_its_role_leaves_out() {
    for role in [RuntimeRole::Client, RuntimeRole::Server] {
        let project = no_package_project();
        let mut nodes = nodes_of_both_roles("Arena");
        nodes[0] = with_component(nodes[0].clone(), PROBE, Table::new());
        nodes.push(placed(project.path(), "Squad", nodes_of_both_roles("Squad")));

        let left_out = [UnloadedComponent::left_out(&package_component())];
        let mut backend = enter(role, project.path(), &file(nodes), &left_out).unwrap();

        assert_eq!(
            running(&backend),
            [held("Arena", role), held("Squad", role)].concat(),
            "{}",
            role.as_str()
        );
        backend.exit().unwrap();
    }
}

#[test]
fn a_file_loaded_during_play_follows_the_role_of_the_game() {
    let role_payload = |node: &mut NodeData, role: &str| {
        let fields = [("role", Value::String(role.to_owned()))];
        let (key, payload) = stable_component_payload("acacia.core.NodeRole", &fields).unwrap();
        node.components = Table::from([(key, payload)]);
    };
    let stored = |mut nodes: Vec<NodeData>, client: usize, server: usize| {
        role_payload(&mut nodes[client], "client");
        role_payload(&mut nodes[server], "server");
        file(nodes)
    };
    for role in [RuntimeRole::Client, RuntimeRole::Server] {
        let project = no_package_project();
        let mut backend = enter(role, project.path(), &node_world_at(1.0), &[]).unwrap();
        let world = &mut backend.session.as_mut().unwrap().app.world;

        let later = stored(nodes_of_both_roles("Later"), 1, 2);
        load_node_file_into_world(world, &later).unwrap();
        let mut loaded: Vec<String> = later
            .nodes
            .iter()
            .filter(|node| world.lookup_by_id(node.id).is_some())
            .map(|node| node.name.to_string())
            .collect();
        loaded.sort();
        assert_eq!(loaded, held("Later", role), "{}", role.as_str());

        let error = load_node_file_into_world(world, &stored(conflicting_nodes("Later"), 0, 1)).unwrap_err();
        assert!(matches!(error, NodeError::InvalidNodeRole(_)), "{error:?}");
        assert!(error.to_string().starts_with(&conflict("Later")), "{error}");
        backend.exit().unwrap();
    }
}

#[test]
fn a_conflict_of_roles_refuses_the_start_where_the_world_or_an_instance_has_it() {
    let project = no_package_project();
    let error = refusal(project.path(), &file(conflicting_nodes("Arena")), &[]);
    assert!(
        error.starts_with(&format!("world load failed: {}", conflict("Arena"))),
        "{error}"
    );

    let mut nodes = conflicting_nodes("Squad");
    let root = node("Squad", None);
    nodes[0].parent = Some(root.id);
    nodes.insert(0, root);
    let world = file(vec![placed(project.path(), "Squad", nodes)]);
    let error = refusal(project.path(), &world, &[]);
    assert!(
        error.starts_with(&format!("world load failed: {}", conflict("Squad"))),
        "{error}"
    );
}

/// The game's program has only the components of its own packages, so one it
/// does not know would be missing without a word.
#[test]
fn a_component_the_game_does_not_know_refuses_the_start() {
    let project = no_package_project();
    let probe = |node| with_component(node, PROBE, Table::new());
    let mut squad = nodes_of_both_roles("Squad");
    squad[2] = probe(squad[2].clone());
    let world = file(vec![probe(node("Arena", None)), placed(project.path(), "Squad", squad)]);

    let error = refusal(project.path(), &world, &[]);
    let unknown = ["Arena", "SquadRules"].map(|node| {
        format!("component '{PROBE}' on node '{node}' is unknown: no engine package or plugin of the game registers it")
    });
    assert_eq!(error, format!("world load failed: {}", unknown.join("; ")));

    let disabled = "requires the disabled engine package 'acacia-probe'; enable it in <name>.acaprj";
    let refused = [UnloadedComponent::refused(&package_component(), disabled.to_owned())];
    let error = refusal(project.path(), &world, &refused);
    let messages = ["Arena", "SquadRules"].map(|node| format!("component '{PROBE}' on node '{node}' {disabled}"));
    assert_eq!(error, format!("world load failed: {}", messages.join("; ")));
}
