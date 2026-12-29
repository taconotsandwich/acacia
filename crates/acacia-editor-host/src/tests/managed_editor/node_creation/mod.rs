use std::cell::{Cell, RefCell};
use std::rc::Rc;

use acacia_editor::state::NodeDimension;
use acacia_script_manifest::editor::{CommandDeclaration, NodeCreationDeclaration};

use super::*;
use crate::editor_services::{EditorServiceInputs, EditorServices, ExtensionServiceError};
use crate::managed_editor::{ExtensionProvider, LoadedEditorDeclarations};
use crate::test_support::world_view::TestWorldView;
use crate::world_view::WorldViews;

fn declaration(id: &str, name: &str, dimension: &str, placement: &str) -> NodeCreationDeclaration {
    NodeCreationDeclaration {
        id: id.into(),
        menu_path: format!("Create/{name}"),
        display_name: name.into(),
        dimension: dimension.into(),
        components: Vec::new(),
        icon_id: String::new(),
        order: 0,
        placement: placement.into(),
        command_id: None,
    }
}

type RecordedDropPoint = Rc<Cell<Option<[f32; 2]>>>;

fn services_with_view(
    session: EditorSession,
    declarations: ManagedEditorDeclarations,
    drop_position: Option<[f32; 3]>,
) -> (Rc<EditorServices>, RecordedDropPoint) {
    crate::initialize_editor_registry();
    let last_drop = Rc::new(Cell::new(None));
    let world_views = drop_position.map(|position| {
        let mut viewport = TestWorldView::new(320, 180);
        viewport.drop_position = position;
        viewport.last_drop_point = Rc::clone(&last_drop);
        WorldViews {
            viewport: Box::new(viewport),
            asset_preview: Box::new(TestWorldView::new(1, 1)),
            game_view: Box::new(TestWorldView::new(1, 1)),
            thumbnails: Box::new(TestWorldView::new(1, 1)),
        }
    });
    let (_, logs) = acacia_console::LogCollector::channel();
    let services = Rc::new(
        EditorServices::new(EditorServiceInputs {
            session: Rc::new(RefCell::new(session)),
            managed_editor: Rc::new(RefCell::new(declarations)),
            dock: acacia_editor::dock::controller::DockState::new(),
            world_views,
            logs,
        })
        .unwrap(),
    );
    (services, last_drop)
}

#[test]
fn declaration_creation_validates_dimension_placement_command_and_preserves_undo() {
    crate::initialize_editor_registry();
    let mut state = acacia_editor::state::EditorState::default();
    state.new_world("assets/worlds/main.acacia");
    let mut session = EditorSession::from_state(state);
    let mut declarations = ManagedEditorDeclarations::default();
    assert!(!create_node_from_declaration(&mut session, &declarations, "test", None).is_success());
    let before = session.snapshot().nodes;
    declarations
        .node_creations
        .push(declaration("test", "Test", "invalid", "none"));
    assert!(!create_node_from_declaration(&mut session, &declarations, "test", None).is_success());
    assert_eq!(session.snapshot().nodes, before);

    declarations.node_creations[0].dimension = "general".into();
    declarations.node_creations[0].placement = "transform3d".into();
    assert!(!create_node_from_declaration(&mut session, &declarations, "test", None).is_success());
    assert_eq!(session.snapshot().nodes, before);

    declarations.node_creations[0].placement = "none".into();
    declarations.node_creations[0].command_id = Some("menu:Create/Test".into());
    assert!(!create_node_from_declaration(&mut session, &declarations, "test", None).is_success());
    assert_eq!(session.snapshot().nodes, before);

    declarations.node_creations[0].command_id = None;
    let result = create_node_from_declaration(&mut session, &declarations, "test", None);
    assert!(result.is_success(), "{result:?}");
    let snapshot = session.snapshot();
    let node = snapshot
        .nodes
        .iter()
        .find(|node| node.id == snapshot.selected_node_id)
        .unwrap();
    assert_eq!(node.dimension, NodeDimension::General);
    assert_eq!(node.name, "Test");
    session.undo();
    assert_eq!(session.snapshot().nodes, before);
}

#[test]
fn declaration_placement_uses_viewport_center_localizes_under_parent_and_falls_back_without_view() {
    let mut state = acacia_editor::state::EditorState::default();
    state.new_world("assets/worlds/main.acacia");
    let session = EditorSession::from_state(state);
    let declarations = ManagedEditorDeclarations {
        node_creations: vec![
            declaration("node3d", "Node3D", "3d", "transform3d"),
            declaration("node3d.origin", "Origin3D", "3d", "none"),
            declaration("node2d", "Node2D", "2d", "transform2d"),
        ],
        ..ManagedEditorDeclarations::default()
    };

    let (services, last_drop) = services_with_view(session, declarations.clone(), Some([5.0, 2.0, -3.0]));
    let result = services.create_node_from_declaration("node3d").unwrap();
    assert!(result.is_success(), "{result:?}");
    assert_eq!(last_drop.get(), Some([160.0, 90.0]));
    let parent_id = {
        let snapshot = services.session().borrow().snapshot();
        let node = snapshot
            .nodes
            .iter()
            .find(|node| node.id == snapshot.selected_node_id)
            .unwrap();
        assert_eq!(node.position, [5.0, 2.0, -3.0]);
        node.id.clone()
    };

    let child_result = services.create_node_from_declaration("node3d").unwrap();
    assert!(child_result.is_success(), "{child_result:?}");
    {
        let snapshot = services.session().borrow().snapshot();
        let child = snapshot
            .nodes
            .iter()
            .find(|node| node.id == snapshot.selected_node_id)
            .unwrap();
        assert_eq!(child.parent_id.as_deref(), Some(parent_id.as_str()));
        assert_eq!(child.position, [0.0, 0.0, 0.0]);
    }

    services.session().borrow_mut().clear_selection();
    last_drop.set(None);
    let origin_result = services.create_node_from_declaration("node3d.origin").unwrap();
    assert!(origin_result.is_success(), "{origin_result:?}");
    assert_eq!(last_drop.get(), None);
    {
        let snapshot = services.session().borrow().snapshot();
        let node = snapshot
            .nodes
            .iter()
            .find(|node| node.id == snapshot.selected_node_id)
            .unwrap();
        assert_eq!(node.position, [0.0, 0.0, 0.0]);
    }

    services.session().borrow_mut().clear_selection();
    let result_2d = services.create_node_from_declaration("node2d").unwrap();
    assert!(result_2d.is_success(), "{result_2d:?}");
    assert_eq!(last_drop.get(), Some([160.0, 90.0]));
    {
        let snapshot = services.session().borrow().snapshot();
        let node = snapshot
            .nodes
            .iter()
            .find(|node| node.id == snapshot.selected_node_id)
            .unwrap();
        assert_eq!(node.transform_2d.as_ref().unwrap().position, [5.0, 2.0]);
    }

    let mut headless_state = acacia_editor::state::EditorState::default();
    headless_state.new_world("assets/worlds/main.acacia");
    let (headless_services, _) = services_with_view(EditorSession::from_state(headless_state), declarations, None);
    let result = headless_services.create_node_from_declaration("node3d").unwrap();
    assert!(result.is_success(), "{result:?}");
    let snapshot = headless_services.session().borrow().snapshot();
    let node = snapshot
        .nodes
        .iter()
        .find(|node| node.id == snapshot.selected_node_id)
        .unwrap();
    assert_eq!(node.position, [0.0, 0.0, 0.0]);
}

#[test]
fn declaration_with_command_id_dispatches_through_extension_commands() {
    let mut state = acacia_editor::state::EditorState::default();
    state.new_world("assets/worlds/main.acacia");
    let (services, _) = services_with_view(EditorSession::from_state(state), Default::default(), None);
    let mut entry = declaration("menu:Create/Custom", "Custom", "general", "none");
    entry.command_id = Some("menu:Create/Custom".into());
    services
        .install_extensions(LoadedEditorDeclarations::from_provider(
            ManagedEditorDeclarations {
                commands: vec![CommandDeclaration {
                    id: "menu:Create/Custom".into(),
                    display_name: "Custom".into(),
                    category: "Create".into(),
                    description: String::new(),
                }],
                node_creations: vec![entry],
                ..ManagedEditorDeclarations::default()
            },
            ExtensionProvider::Linked,
        ))
        .unwrap();
    let before = services.session().borrow().snapshot().nodes;
    let error = services.create_node_from_declaration("menu:Create/Custom").unwrap_err();
    assert!(
        matches!(
            error,
            ExtensionServiceError::MissingRustCommandHandler { ref id } if id == "menu:Create/Custom"
        ),
        "{error:?}"
    );
    assert_eq!(services.session().borrow().snapshot().nodes, before);
}
