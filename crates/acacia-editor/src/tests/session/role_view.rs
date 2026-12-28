//! The Hierarchy viewed as a server or a client: what its rows and the
//! Inspector's sections say, and when the session asks.

use std::sync::Arc;

use acacia_api_desc::RoleScope;
use acacia_api_manifest::DescriptorManifest;
use acacia_binary::Value;
use acacia_import::authoring_components;
use acacia_node::{NODE_FILE_FORMAT, NodeHeader, NodeSettings};
use uuid::Uuid;

use super::play::inspector;
use super::{EditorSession, Node};
use crate::presentation::{
    hierarchy::{HierarchyRow, world_hierarchy_rows},
    inspector::InspectorRow,
    role_view::RoleView,
};
use crate::state::EditorState;

const ONLY_SERVER: &str = "Not loaded by the client: this node is only in the server.";
const ONLY_CLIENT: &str = "Not loaded by the server: this node is only in the client.";
const NO_RENDERING: &str = "Not loaded by the server: its package 'acacia-rendering' is not in the server.";

fn id(number: u128) -> String {
    Uuid::from_u128(number).to_string()
}

fn with_component(mut node: Node, name: &str, fields: &[(&str, &str)]) -> Node {
    let fields = fields
        .iter()
        .map(|(field, value)| ((*field).to_owned(), Value::String((*value).to_owned())));
    node.components.insert(name.to_owned(), Value::Table(fields.collect()));
    node
}

/// `node` as saved for a game of `role` only.
pub(super) fn in_role(node: Node, role: &str) -> Node {
    with_component(node, "NodeRole", &[("role", role)])
}

/// `node` with a text, a mask and a script.
fn dressed(node: Node) -> Node {
    let mut node = with_component(with_component(node, "TextRenderer", &[]), "RenderLayers", &[]);
    node.scripts
        .insert("Game.Greeter".to_owned(), Value::Table(Default::default()));
    node
}

/// Level holds Spawner, which is only in the server and holds Point, and Hud,
/// which is only in the client. The project enables the rendering package,
/// which no server has.
fn level_session() -> (tempfile::TempDir, EditorSession) {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        acacia_project::manifest::find_project_manifest(std::path::Path::new(&project.path())).unwrap(),
        "[engine.packages]\nenabled = [\"acacia-rendering\"]\n",
    )
    .unwrap();

    let mut manifest = DescriptorManifest::new();
    let authoring = authoring_components();
    for name in ["TextRenderer", "RenderLayers", "NodeRole"] {
        let component = authoring.registry().get_by_name(name).unwrap();
        manifest.components.push(component.component_descriptor.clone());
    }

    let mut state = EditorState::default();
    state.set_project("Roles", project.path().display().to_string(), "Loaded");
    state.set_world_document(
        "assets/worlds/main.acacia",
        &NodeHeader {
            id: Uuid::from_u128(1000),
            name: "main".to_owned(),
            format_version: NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        },
    );
    state.set_component_manifest(manifest);
    state.set_nodes(vec![
        dressed(Node::new(id(1), "Level")),
        in_role(Node::new(id(2), "Spawner").with_parent_id(Some(id(1))), "server"),
        Node::new(id(3), "Point").with_parent_id(Some(id(2))),
        in_role(dressed(Node::new(id(4), "Hud")), "client")
            .with_parent_id(Some(id(1)))
            .with_order(1),
    ]);
    (project, EditorSession::from_state(state))
}

fn view_as(session: &mut EditorSession, role: RoleScope) {
    session.presentation_mut().hierarchy.role = role;
}

fn rows(session: &EditorSession) -> Vec<HierarchyRow> {
    world_hierarchy_rows(&session.snapshot())
}

/// The rows a role does not load, by name, each with the reason it gives.
pub(super) fn outside_rows(session: &EditorSession) -> Vec<(String, String)> {
    rows(session)
        .into_iter()
        .filter_map(|row| Some((row.name, row.outside_role?)))
        .collect()
}

/// The reason each section header of the Inspector gives, by its title.
fn headers(session: &EditorSession) -> Vec<(String, Option<String>)> {
    inspector(session)
        .rows
        .into_iter()
        .filter(|row| row.editor_kind == "section-header")
        .map(|row| (row.group, row.outside_role))
        .collect()
}

/// The section headers that give a reason, by title.
fn outside_headers(session: &EditorSession) -> Vec<(String, String)> {
    headers(session)
        .into_iter()
        .filter_map(|(title, reason)| Some((title, reason?)))
        .collect()
}

fn said(rows: &[(&str, &str)]) -> Vec<(String, String)> {
    rows.iter()
        .map(|(name, reason)| ((*name).to_owned(), (*reason).to_owned()))
        .collect()
}

#[test]
fn rows_say_what_a_game_of_the_viewed_role_does_not_load() {
    let (_project, mut session) = level_session();
    assert_eq!(session.snapshot().presentation.hierarchy.role, RoleScope::Any);
    let both = rows(&session);
    assert_eq!(both.len(), 4);
    assert!(both.iter().all(|row| row.outside_role.is_none()));

    view_as(&mut session, RoleScope::Client);
    assert_eq!(
        outside_rows(&session),
        said(&[
            ("Spawner", ONLY_SERVER),
            (
                "Point",
                "Not loaded by the client: node 'Spawner' above it is only in the server."
            ),
        ])
    );

    view_as(&mut session, RoleScope::Server);
    assert_eq!(outside_rows(&session), said(&[("Hud", ONLY_CLIENT)]));
    let server = rows(&session)
        .into_iter()
        .map(|row| HierarchyRow {
            outside_role: None,
            ..row
        })
        .collect::<Vec<_>>();
    assert_eq!(server, both, "nothing else of a row changes");

    view_as(&mut session, RoleScope::Any);
    assert_eq!(rows(&session), both);
}

#[test]
fn a_filtered_row_keeps_the_reason_of_the_node_above_it() {
    let (_project, mut session) = level_session();
    session.presentation_mut().hierarchy.filter = "point".into();
    view_as(&mut session, RoleScope::Client);

    assert_eq!(
        outside_rows(&session),
        said(&[(
            "Point",
            "Not loaded by the client: node 'Spawner' above it is only in the server."
        )])
    );
    assert_eq!(rows(&session).len(), 1);
}

#[test]
fn a_wrong_role_is_an_issue_of_its_row_while_a_role_is_viewed() {
    let mut state = EditorState::default();
    let (_project, session) = level_session();
    let snapshot = session.snapshot();
    state.set_world_document(
        "assets/worlds/main.acacia",
        &NodeHeader {
            id: Uuid::from_u128(1000),
            name: "main".to_owned(),
            format_version: NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        },
    );
    let mut nodes = snapshot.nodes.to_vec();
    nodes[2] = with_component(in_role(nodes[2].clone(), "client"), "Game.Missing", &[]);
    nodes[3] = in_role(nodes[3].clone(), "referee");
    state.set_component_manifest(DescriptorManifest {
        components: snapshot.component_descriptors.to_vec(),
        ..DescriptorManifest::new()
    });
    state.set_nodes(nodes);
    let mut session = EditorSession::from_state(state);

    let issues = |session: &EditorSession| {
        rows(session)
            .into_iter()
            .map(|row| (row.name, row.issue_count, row.issue_tooltip))
            .collect::<Vec<_>>()
    };
    let both = issues(&session);
    let (point, hud) = (both[2].1, both[3].1);
    assert!(point > 0, "the unknown component is an issue of its own: {both:?}");

    for role in [RoleScope::Client, RoleScope::Server] {
        view_as(&mut session, role);
        let viewed = issues(&session);
        assert_eq!(viewed[..2], both[..2]);
        assert_eq!(viewed[2].1, point + 1);
        assert!(
            viewed[2]
                .2
                .starts_with("node 'Point' is only in the client, but node 'Spawner' above it is only in the server"),
            "{}",
            viewed[2].2
        );
        assert!(viewed[2].2.ends_with(&format!(" (+{point} more)")), "{}", viewed[2].2);
        assert_eq!(viewed[3].1, hud + 1);
        assert!(viewed[3].2.starts_with("node 'Hud': NodeRole: "), "{}", viewed[3].2);
    }

    view_as(&mut session, RoleScope::Any);
    assert_eq!(issues(&session), both);
}

#[test]
fn a_component_outside_the_viewed_role_says_so_on_its_section() {
    let (_project, mut session) = level_session();
    session.select_node(&id(1));
    let both = inspector(&session).rows;
    assert_eq!(outside_headers(&session), []);

    view_as(&mut session, RoleScope::Client);
    assert_eq!(outside_headers(&session), []);

    view_as(&mut session, RoleScope::Server);
    let outside = outside_headers(&session);
    assert_eq!(outside.len(), 1, "{outside:?}");
    assert_eq!(outside[0].1, NO_RENDERING);
    let server = inspector(&session).rows;
    let text = server.iter().find(|row| row.outside_role.is_some()).unwrap();
    assert_eq!(text.component, "TextRenderer");
    let server = server
        .iter()
        .cloned()
        .map(|row| InspectorRow {
            outside_role: None,
            ..row
        })
        .collect::<Vec<_>>();
    assert_eq!(server, both, "every field stays as editable as it was");
}

#[test]
fn every_section_of_a_node_outside_the_viewed_role_says_so() {
    let (_project, mut session) = level_session();
    view_as(&mut session, RoleScope::Server);
    session.select_node(&id(4));

    let shown = headers(&session);
    assert!(shown.len() >= 4, "{shown:?}");
    assert!(
        shown.iter().all(|(_, reason)| reason.as_deref() == Some(ONLY_CLIENT)),
        "{shown:?}"
    );

    session.select_node(&id(2));
    assert_eq!(outside_headers(&session), []);
}

#[test]
fn a_section_of_several_nodes_says_so_when_the_role_loads_it_of_none() {
    let (_project, mut session) = level_session();
    view_as(&mut session, RoleScope::Server);

    session.select_nodes(&[id(1), id(4)]);
    let snapshot = session.snapshot();
    assert_eq!(snapshot.inspector_selection_count, 2);
    let outside = outside_headers(&session);
    assert_eq!(outside.len(), 1, "{outside:?}");
    let first = if snapshot.inspector_target_id == id(1) {
        NO_RENDERING
    } else {
        ONLY_CLIENT
    };
    assert_eq!(outside[0].1, first);
}

#[test]
fn viewing_both_roles_asks_nothing() {
    let (_project, mut session) = level_session();
    let untouched = format!("{:?}", RoleView::default());
    assert!(session.snapshot().outside_role.is_none());
    assert_eq!(format!("{:?}", session.role_view), untouched);

    view_as(&mut session, RoleScope::Client);
    assert!(session.snapshot().outside_role.is_some());
    assert_ne!(format!("{:?}", session.role_view), untouched);
}

#[test]
fn a_world_that_does_not_change_is_asked_once() {
    let (_project, mut session) = level_session();
    view_as(&mut session, RoleScope::Server);
    let asked = session.snapshot().outside_role.unwrap();

    session.select_node(&id(2));
    session.presentation_mut().hierarchy.filter = "hud".into();
    assert!(Arc::ptr_eq(&asked, &session.snapshot().outside_role.unwrap()));

    session.rename_node(&id(4), "Overlay");
    assert!(!Arc::ptr_eq(&asked, &session.snapshot().outside_role.unwrap()));
    session.presentation_mut().hierarchy.filter.clear();
    assert_eq!(outside_rows(&session), said(&[("Overlay", ONLY_CLIENT)]));
}

#[test]
fn enabling_a_package_changes_what_the_viewed_role_loads() {
    let (project, mut session) = level_session();
    session.select_node(&id(1));
    view_as(&mut session, RoleScope::Client);
    assert_eq!(outside_headers(&session), []);

    std::fs::write(
        acacia_project::manifest::find_project_manifest(project.path()).unwrap(),
        "[engine.packages]\nenabled = []\n",
    )
    .unwrap();

    let outside = outside_headers(&session);
    assert_eq!(outside.len(), 1, "{outside:?}");
    assert_eq!(
        outside[0].1,
        "Not loaded by the client: its package 'acacia-rendering' is not in the client."
    );
}

#[test]
fn another_project_is_asked_with_its_own_packages() {
    let (_project, mut session) = level_session();
    let other = tempfile::tempdir().unwrap();
    let other = other.path().join("other");
    EditorSession::create_project(&other, None).unwrap();
    view_as(&mut session, RoleScope::Client);
    assert!(session.snapshot().outside_role.is_some());

    session.replace_project(&other).unwrap();

    assert_eq!(format!("{:?}", session.role_view), format!("{:?}", RoleView::default()));
    assert_eq!(
        session.snapshot().presentation.hierarchy.role,
        RoleScope::Client,
        "the choice outlives the project, as the filter does"
    );
}
