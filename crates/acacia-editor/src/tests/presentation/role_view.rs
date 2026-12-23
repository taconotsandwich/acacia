use acacia_binary::Value;
use acacia_import::RoleIssue;
use acacia_node::{NODE_FILE_FORMAT, NodeHeader, NodeSettings};

use super::*;
use crate::state::Node;

fn id(number: u128) -> String {
    Uuid::from_u128(number).to_string()
}

fn component(mut node: Node, name: &str, fields: &[(&str, &str)]) -> Node {
    let fields = fields
        .iter()
        .map(|(field, value)| ((*field).to_owned(), Value::String((*value).to_owned())));
    node.components.insert(name.to_owned(), Value::Table(fields.collect()));
    node
}

/// A world of a text for the server only, and one for both roles.
fn texts() -> EditorState {
    let mut state = EditorState::default();
    state.set_world_document(
        "assets/worlds/main.acacia",
        &NodeHeader {
            id: Uuid::from_u128(1000),
            name: "main".to_owned(),
            format_version: NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        },
    );
    state.set_nodes(vec![
        component(
            component(Node::new(id(1), "Log"), "TextRenderer", &[]),
            "NodeRole",
            &[("role", "server")],
        ),
        component(Node::new(id(2), "Sign"), "TextRenderer", &[]),
    ]);
    state
}

fn text_key() -> String {
    let text = AUTHORING.registry().get_by_name("TextRenderer").unwrap();
    text.descriptor.id.to_string()
}

fn write_manifest(project: &Path, packages: &str) {
    std::fs::write(
        project.join("acacia.toml"),
        format!("[engine.packages]\nenabled = [{packages}]\n"),
    )
    .unwrap();
}

#[test]
fn every_reason_names_the_viewed_role_and_what_leaves_it_out() {
    let (client, server) = (RuntimeRole::Client, RuntimeRole::Server);
    assert_eq!(
        node_reason(client, None),
        "Not loaded by the client: this node is only in the server."
    );
    assert_eq!(
        node_reason(server, Some("Hud")),
        "Not loaded by the server: node 'Hud' above it is only in the client."
    );

    let reason = |role, packages| {
        component_reason(
            role,
            OutsideComponent {
                name: "TextRenderer",
                packages,
            },
        )
    };
    assert_eq!(
        reason(client, None),
        "Not loaded by the client: this component is only in the server."
    );
    assert_eq!(
        reason(server, Some(&["acacia-ui"])),
        "Not loaded by the server: its package 'acacia-ui' is not in the server."
    );
    assert_eq!(
        reason(server, Some(&["acacia-ui", "acacia-text"])),
        "Not loaded by the server: the server has none of its packages: 'acacia-ui', 'acacia-text'."
    );
}

#[test]
fn an_answer_is_read_by_the_ids_and_keys_of_the_editor() {
    let file = texts().to_expanded_node_file().unwrap();
    let (log, sign) = (Uuid::from_u128(1), Uuid::from_u128(2));
    let outside = OutsideRole {
        nodes: HashMap::from([(sign, log), (log, log)]),
        components: HashMap::from([(
            sign,
            HashMap::from([(
                "text".to_owned(),
                OutsideComponent {
                    name: "TextRenderer",
                    packages: None,
                },
            )]),
        )]),
        issues: vec![RoleIssue {
            node: log,
            message: "no such role".to_owned(),
        }],
    };

    let world = OutsideWorld::new(&file, outside, RuntimeRole::Client);

    assert_eq!(
        world.node(&id(1)),
        Some("Not loaded by the client: this node is only in the server.")
    );
    assert_eq!(
        world.node(&id(2)),
        Some("Not loaded by the client: node 'Log' above it is only in the server.")
    );
    assert_eq!(world.node(&id(3)), None);
    assert_eq!(
        world.component(&id(2), "text"),
        Some("Not loaded by the client: this component is only in the server.")
    );
    assert_eq!(world.component(&id(2), "other"), None);
    assert_eq!(world.component(&id(1), "text"), None);
    assert_eq!(*world.issues(), HashMap::from([(id(1), "no such role".to_owned())]));
}

#[test]
fn a_world_is_asked_again_only_for_another_role_or_after_a_change() {
    let view = RoleView::default();
    let mut state = texts();
    let client = view.project(&state, RuntimeRole::Client).unwrap();
    assert!(client.node(&id(1)).is_some());
    state.select_node(&id(1));
    assert!(Arc::ptr_eq(
        &client,
        &view.project(&state, RuntimeRole::Client).unwrap()
    ));

    let server = view.project(&state, RuntimeRole::Server).unwrap();
    assert_eq!(server.node(&id(1)), None);

    let client = view.project(&state, RuntimeRole::Client).unwrap();
    state.rename_selected_node("Journal").unwrap();
    let renamed = view.project(&state, RuntimeRole::Client).unwrap();
    assert!(!Arc::ptr_eq(&client, &renamed));

    state.set_component_manifest(acacia_api_manifest::DescriptorManifest::new());
    let described = view.project(&state, RuntimeRole::Client).unwrap();
    assert!(!Arc::ptr_eq(&renamed, &described));

    view.clear();
    assert!(!Arc::ptr_eq(
        &described,
        &view.project(&state, RuntimeRole::Client).unwrap()
    ));
}

#[test]
fn a_state_without_a_world_has_no_answer() {
    let view = RoleView::default();
    assert!(view.project(&EditorState::default(), RuntimeRole::Client).is_none());
}

#[test]
fn components_are_outside_for_the_packages_the_project_enables() {
    let project = tempfile::tempdir().unwrap();
    let view = RoleView::default();
    let state = texts();
    let sign = |role| {
        let outside = view.project(&state, role).unwrap();
        outside.component(&id(2), &text_key()).map(str::to_owned)
    };
    assert_eq!(sign(RuntimeRole::Server), None, "no manifest was read yet");

    write_manifest(project.path(), r#""acacia-rendering""#);
    view.reread_packages(project.path());
    assert_eq!(
        sign(RuntimeRole::Server).as_deref(),
        Some("Not loaded by the server: its package 'acacia-rendering' is not in the server.")
    );
    assert_eq!(sign(RuntimeRole::Client), None);

    write_manifest(project.path(), "");
    view.reread_packages(project.path());
    assert_eq!(
        sign(RuntimeRole::Client).as_deref(),
        Some("Not loaded by the client: its package 'acacia-rendering' is not in the client.")
    );
}

#[test]
fn a_manifest_that_enables_the_same_packages_keeps_the_answer() {
    let project = tempfile::tempdir().unwrap();
    let view = RoleView::default();
    let state = texts();
    write_manifest(project.path(), "");
    view.reread_packages(project.path());
    let answer = view.project(&state, RuntimeRole::Client).unwrap();
    assert!(answer.component(&id(2), &text_key()).is_some());

    for manifest in ["[engine.packages]\nenabled = [ ]\n", "not a manifest"] {
        std::fs::write(project.path().join("acacia.toml"), manifest).unwrap();
        view.reread_packages(project.path());
        assert!(
            Arc::ptr_eq(&answer, &view.project(&state, RuntimeRole::Client).unwrap()),
            "{manifest}"
        );
    }
}
