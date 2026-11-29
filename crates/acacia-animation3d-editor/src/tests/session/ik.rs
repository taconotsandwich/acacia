use std::path::PathBuf;

use acacia_animation3d::graph::authoring::{
    ANIMATION_GRAPH_DOMAIN_VERSION, AnimationGraphSchema, animation_graph_domain,
};
use acacia_graph::{GraphElementId, GraphId, GraphSchemaProvider, GraphSourceDocument};
#[cfg(feature = "graph")]
use acacia_graph_editor::session::GraphEditing;

use super::*;
use crate::ik_authoring::IkPanelView;
use acacia_editor::session::EditorCommandStatus;

struct Fixture {
    _temp: tempfile::TempDir,
    session: EditorSession,
    source: PathBuf,
    chain: NodeId,
    blend: NodeId,
    target: VariableId,
}

/// A saved animation graph with a chain and a node the panel does not edit,
/// open in the editor with the chain selected.
fn fixture() -> Fixture {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap().join("ik");
    let (mut session, _) = EditorSession::create_project(&root, None).unwrap();
    let source = root.join("assets/graphs/ik.acaciadata");
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();

    let schema = AnimationGraphSchema::new().schema();
    let node = |key: &str| {
        let kind = schema
            .nodes
            .iter()
            .find(|kind| kind.reference.key.as_str() == key);
        kind.unwrap().instantiate([0.0, 0.0], None).unwrap()
    };
    let target = GraphVariable {
        id: VariableId::new(),
        name: "target".into(),
        data_type: descriptor(Keys::TYPE_VEC3).unwrap(),
        scope: VariableScope::Input,
        default_value: Some(GraphValue::Vec3([0.0, 1.0, 0.0])),
        order: 0,
        extensions: OpaqueTable::new(),
    };
    let mut document = GraphDocument::new(
        GraphId::new(),
        animation_graph_domain(),
        ANIMATION_GRAPH_DOMAIN_VERSION,
    );
    let (chain, blend) = (node(Keys::NODE_IK_CHAIN), node(Keys::NODE_BLEND));
    let (chain_id, blend_id, target_id) = (chain.id, blend.id, target.id);
    document.nodes.extend([chain, blend]);
    document.variables.push(target);
    let saved = GraphSourceDocument::from_graph(document).unwrap();
    std::fs::write(&source, saved.source_bytes()).unwrap();

    // Registered rather than refreshed: a refresh analyses the source, and this bare
    // project registers no compiler for the animation domain.
    let registered = session.register_asset("assets/graphs/ik.acaciadata");
    assert!(registered.is_success(), "{registered:?}");
    let asset = session
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/graphs/ik.acaciadata")
        .unwrap()
        .id
        .clone();
    session.select_asset(&asset);
    session
        .graphs_mut()
        .replace_graph_schemas(vec![schema], None);
    assert!(session.graphs().graph_snapshot().is_some());
    let mut fixture = Fixture {
        _temp: temp,
        session,
        source,
        chain: chain_id,
        blend: blend_id,
        target: target_id,
    };
    fixture.select(chain_id);
    fixture
}

impl Fixture {
    fn select(&mut self, node: NodeId) {
        self.session
            .graphs_mut()
            .select_graph_element(Some(GraphElementId::Node(node)), false);
    }

    fn opened(mut self) -> Self {
        assert!(self.session.open_ik_editor().is_success());
        self
    }

    fn view(&self) -> IkPanelView {
        self.session
            .snapshot()
            .extensions
            .get::<IkPanelView>()
            .cloned()
            .unwrap()
    }

    fn bytes(&self) -> Vec<u8> {
        std::fs::read(&self.source).unwrap()
    }

    fn saved(&self) -> GraphDocument {
        let bytes = self.bytes();
        GraphSourceDocument::parse(&bytes).unwrap().graph().clone()
    }

    fn default_of(&self, variable: VariableId) -> Option<GraphValue> {
        let saved = self.saved();
        let found = saved.variables.iter().find(|found| found.id == variable);
        found.unwrap().default_value.clone()
    }

    fn set(&mut self, path: &str, value: &str) -> EditorCommandResult {
        let edit = IkEdit::Set { path, value };
        self.session.edit_ik_field(self.chain, edit)
    }

    fn value(&self, path: &str) -> String {
        let view = self.view();
        let row = view.rows.iter().find(|row| row.path == path);
        row.unwrap().value.clone()
    }
}

#[test]
fn the_panel_opens_on_a_selected_inverse_kinematics_node_and_follows_the_selection() {
    let mut fixture = fixture();
    let blend = fixture.blend;
    fixture.select(blend);
    assert!(!fixture.session.open_ik_editor().is_success());
    assert!(fixture.session.preview_owners().is_empty());
    assert!(
        fixture
            .session
            .snapshot()
            .extensions
            .get::<IkPanelView>()
            .is_none()
    );

    let chain = fixture.chain;
    fixture.select(chain);
    assert!(fixture.session.open_ik_editor().is_success());
    let view = fixture.view();
    assert_eq!(view.node, Some(chain));
    assert!(!view.title.is_empty());
    assert_eq!(fixture.value(Keys::PROPERTY_SOLVER), "FABRIK");
    assert_eq!(
        fixture.session.open_ik_editor().status,
        EditorCommandStatus::NoOp
    );
    assert_eq!(fixture.session.preview_owners().len(), 1);

    fixture.select(blend);
    let view = fixture.view();
    assert_eq!(view.node, None);
    assert!(view.rows.is_empty() && view.issues.is_empty());
    assert!(fixture.session.close_ik_editor().is_success());
    assert!(
        fixture
            .session
            .snapshot()
            .extensions
            .get::<IkPanelView>()
            .is_none()
    );
    assert!(fixture.session.preview_owners().is_empty());
}

#[test]
fn a_field_edit_saves_as_one_history_entry() {
    let mut fixture = fixture().opened();
    let before = fixture.bytes();
    assert!(fixture.set(Keys::PROPERTY_SOLVER, "CCD").is_success());
    assert_eq!(fixture.value(Keys::PROPERTY_SOLVER), "CCD");
    assert_ne!(fixture.bytes(), before);
    assert!(fixture.session.undo().is_success());
    assert_eq!(fixture.bytes(), before);
    assert_eq!(fixture.value(Keys::PROPERTY_SOLVER), "FABRIK");
    assert!(fixture.session.redo().is_success());
    assert_eq!(fixture.value(Keys::PROPERTY_SOLVER), "CCD");
}

#[test]
fn a_refused_edit_or_a_stale_node_says_why_and_leaves_the_document() {
    let mut fixture = fixture().opened();
    let before = fixture.bytes();
    let refused = fixture.set(Keys::PROPERTY_SOLVER, "Newton");
    assert_eq!(refused.status, EditorCommandStatus::Failed);
    assert!(refused.message.contains("FABRIK"), "{}", refused.message);
    let stale = fixture.set("acacia.animation3d.property.nope", "1");
    assert!(stale.message.contains("no longer"), "{}", stale.message);
    let gone = fixture
        .session
        .bind_new_ik_variable(NodeId::new(), Keys::PROPERTY_TARGET_PARAM);
    assert_eq!(gone.status, EditorCommandStatus::Failed);
    let chain = fixture.chain;
    let not_a_binding = fixture
        .session
        .bind_new_ik_variable(chain, Keys::PROPERTY_SOLVER);
    assert_eq!(not_a_binding.status, EditorCommandStatus::Failed);
    assert_eq!(fixture.bytes(), before);
}

#[test]
fn a_new_variable_and_its_binding_undo_together_and_keep_every_name_unique() {
    let mut fixture = fixture().opened();
    let chain = fixture.chain;
    let before = fixture.bytes();
    let path = Keys::PROPERTY_TARGET_PARAM;
    let bound = fixture.session.bind_new_ik_variable(chain, path);
    assert!(bound.is_success(), "{}", bound.message);
    let saved = fixture.saved();
    let created = saved.variables.last().unwrap().clone();
    assert_eq!(created.data_type.key.as_str(), Keys::TYPE_VEC3);
    assert_eq!(fixture.value(path), created.id.to_string());
    assert_ne!(created.id, fixture.target);

    let again = fixture.session.bind_new_ik_variable(chain, path);
    assert!(again.is_success(), "{}", again.message);
    let saved = fixture.saved();
    let newest = saved.variables.last().unwrap();
    assert_eq!(newest.name, format!("{} 2", created.name));

    assert!(fixture.session.undo().is_success());
    assert!(fixture.session.undo().is_success());
    assert_eq!(fixture.bytes(), before);
    assert_eq!(fixture.value(path), "");
}

#[test]
fn a_moved_target_stays_out_of_the_document_until_it_is_kept() {
    let mut fixture = fixture().opened();
    let target = fixture.target;
    let before = fixture.bytes();
    let revision = fixture.view().preview_revision;
    let moved = [2.0, 3.0, 4.0];
    assert!(
        fixture
            .session
            .move_ik_target(target, Some(moved))
            .is_success()
    );
    let view = fixture.view();
    assert_eq!(view.moved.get(&target), Some(&moved));
    assert!(view.preview_revision > revision);
    assert_eq!(fixture.bytes(), before);

    // Where it stood, for a cancelled drag.
    assert!(fixture.session.move_ik_target(target, None).is_success());
    assert!(fixture.view().moved.is_empty());

    fixture.session.move_ik_target(target, Some(moved));
    assert!(fixture.session.reset_ik_targets().is_success());
    assert!(fixture.view().moved.is_empty());
    assert_eq!(fixture.bytes(), before);

    fixture.session.move_ik_target(target, Some(moved));
    assert!(fixture.session.keep_ik_targets().is_success());
    assert!(fixture.view().moved.is_empty());
    assert_eq!(fixture.default_of(target), Some(GraphValue::Vec3(moved)));
    assert!(fixture.session.undo().is_success());
    assert_eq!(fixture.bytes(), before);

    assert_eq!(
        fixture.session.keep_ik_targets().status,
        EditorCommandStatus::NoOp
    );
}

#[test]
fn a_move_of_a_variable_the_document_lost_is_forgotten() {
    let mut fixture = fixture().opened();
    let chain = fixture.chain;
    let path = Keys::PROPERTY_TARGET_PARAM;
    assert!(
        fixture
            .session
            .bind_new_ik_variable(chain, path)
            .is_success()
    );
    let created = fixture.saved().variables.last().unwrap().id;
    fixture
        .session
        .move_ik_target(created, Some([1.0, 0.0, 0.0]));
    assert_eq!(fixture.view().moved.len(), 1);
    assert!(fixture.session.undo().is_success());
    assert!(fixture.view().moved.is_empty());
}

#[test]
fn a_skeleton_that_will_not_read_shows_as_an_issue_and_undoes_away() {
    let mut fixture = fixture().opened();
    let named = AssetId::new();
    let (set, _) = fixture.session.graphs_mut().set_graph_setting_by_text(
        Keys::PROPERTY_SKELETON,
        None,
        &named.to_string(),
    );
    assert!(set.is_success(), "{}", set.message);
    let view = fixture.view();
    assert_eq!(view.skeleton, Some(named));
    assert!(view.bones.is_none() && view.pose.is_none());
    let skeleton_issues = |view: &IkPanelView| -> Vec<String> {
        let about = view.issues.iter();
        about
            .filter(|issue| issue.path == Keys::PROPERTY_SKELETON)
            .map(|issue| issue.message.clone())
            .collect()
    };
    let unreadable = skeleton_issues(&view);
    assert_eq!(unreadable.len(), 1, "{:?}", view.issues);
    assert!(unreadable[0].contains(&named.to_string()), "{unreadable:?}");
    assert_eq!(ik_skeleton(&fixture.saved()), Some(named));

    assert!(fixture.session.undo().is_success());
    let view = fixture.view();
    assert_eq!(view.skeleton, None);
    assert_eq!(
        skeleton_issues(&view),
        ["Choose the skeleton in this graph's settings."]
    );
}

#[test]
fn closing_the_graph_ends_the_panel_and_play_does_not() {
    let mut fixture = fixture().opened();
    let target = fixture.target;
    fixture
        .session
        .move_ik_target(target, Some([1.0, 0.0, 0.0]));
    let mut editor = IkEditor {
        graph: AssetId::new(),
        named: None,
        skeleton: None,
        skeleton_error: None,
        moved: BTreeMap::new(),
        revision: 0,
    };
    for event in [PreviewEvent::PlayEntered, PreviewEvent::PlayExited] {
        let disposition = editor.on_event(event, &mut fixture.session);
        assert!(matches!(disposition, PreviewDisposition::Keep));
    }
    assert_eq!(fixture.view().moved.len(), 1);

    let before = fixture.bytes();
    assert!(fixture.session.clear_selection().is_success());
    assert!(fixture.session.preview_owners().is_empty());
    assert!(
        fixture
            .session
            .snapshot()
            .extensions
            .get::<IkPanelView>()
            .is_none()
    );
    assert_eq!(fixture.bytes(), before);
    assert!(!fixture.session.keep_ik_targets().is_success());
}

#[test]
fn a_closed_panel_refuses_to_move_targets() {
    let mut fixture = fixture();
    let target = fixture.target;
    assert!(!fixture.session.move_ik_target(target, None).is_success());
    assert!(!fixture.session.reset_ik_targets().is_success());
    assert_eq!(
        fixture.session.close_ik_editor().status,
        EditorCommandStatus::NoOp
    );
}
