use std::cell::{Cell, RefCell};
use std::rc::Rc;

use acacia_editor::session::{EditorCommandResult, EditorRefreshHint, EditorSession};
use acacia_editor::state::{EditorState, Node};
use uuid::Uuid;

use super::*;
use crate::render_coordinator::VisibleRenderers;
use crate::test_support::world_view::TestWorldView;

const NO_ROTATION: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
const NO_SCALE: [f32; 3] = [1.0; 3];
const START: [f32; 3] = [0.0; 3];
const DRAGGED_TO: [f32; 3] = [1.0, 2.0, 3.0];

/// What one view was asked to show.
struct Shown {
    reloads: Rc<Cell<usize>>,
    edits: Rc<RefCell<Vec<Vec<Uuid>>>>,
    refuses: Rc<Cell<bool>>,
}

impl Shown {
    fn of(view: &TestWorldView) -> Self {
        Self {
            reloads: Rc::clone(&view.reload_count),
            edits: Rc::clone(&view.edits),
            refuses: Rc::clone(&view.refuses_edits),
        }
    }

    /// The reloads and the edited nodes since the last call.
    fn take(&self) -> (usize, Vec<Vec<Uuid>>) {
        (self.reloads.replace(0), self.edits.take())
    }
}

struct Views {
    render: RenderCoordinator,
    viewport: Shown,
    game_view: Shown,
}

impl Views {
    fn new() -> Self {
        let viewport = TestWorldView::new(1, 1);
        let game_view = TestWorldView::new(1, 1);
        let (viewport_shown, game_view_shown) = (Shown::of(&viewport), Shown::of(&game_view));
        let render = RenderCoordinator::new(
            Some(VisibleRenderers {
                viewport: Box::new(viewport),
                asset_preview: Box::new(TestWorldView::new(1, 1)),
                game_view: Box::new(game_view),
            }),
            0,
        );
        Self {
            render,
            viewport: viewport_shown,
            game_view: game_view_shown,
        }
    }

    fn refresh(&self, session: &mut EditorSession, result: &EditorCommandResult) {
        assert!(result.is_success(), "{result:?}");
        self.render.refresh_editor(session, &result.refresh_hints);
    }

    #[track_caller]
    fn assert_both_edited(&self, nodes: &[&str]) {
        let nodes: Vec<Uuid> = nodes.iter().map(|node| Uuid::parse_str(node).unwrap()).collect();
        assert_eq!(self.viewport.take(), (0, vec![nodes.clone()]));
        assert_eq!(self.game_view.take(), (0, vec![nodes]));
    }

    #[track_caller]
    fn assert_both_reloaded(&self) {
        assert_eq!(self.viewport.take(), (1, Vec::new()));
        assert_eq!(self.game_view.take(), (1, Vec::new()));
    }
}

fn node_id(index: usize) -> String {
    Uuid::from_u128(index as u128 + 1).to_string()
}

/// A manifest that describes the component `RenderLayers`.
fn layers_manifest() -> acacia_api_manifest::DescriptorManifest {
    let mut layers = acacia_api_desc::ComponentDescriptor::new(
        acacia_api_desc::DescriptorKey::new("acacia.core.RenderLayers").unwrap(),
        "RenderLayers",
        acacia_api_desc::ComponentDimension::Any,
    );
    layers.fields.push(acacia_api_desc::FieldDescriptor::new(
        "mask",
        acacia_api_desc::FieldType::U32,
    ));
    let mut manifest = acacia_api_manifest::DescriptorManifest::new();
    manifest.components.push(layers);
    manifest
}

/// A session over three nodes, the last with a `RenderLayers`, and views that show it.
fn shown_session() -> (EditorSession, Views) {
    crate::initialize_editor_registry();
    let mut state = EditorState::default();
    state.set_component_manifest(layers_manifest());
    state.new_world("assets/worlds/main.acacia");
    let mut nodes: Vec<Node> = (0..3)
        .map(|index| Node::new(node_id(index), format!("Node {index}")))
        .collect();
    nodes[2]
        .components
        .insert("RenderLayers".into(), acacia_binary::Table::new().into());
    state.set_nodes(nodes);
    state.select_node(&node_id(1));
    let mut session = EditorSession::from_state(state);
    let views = Views::new();
    views.render.refresh_editor(&mut session, &[EditorRefreshHint::World]);
    views.assert_both_reloaded();
    (session, views)
}

fn preview(session: &mut EditorSession, node: usize, position: [f32; 3]) -> EditorCommandResult {
    session.set_node_transform_preview(&node_id(node), position, NO_ROTATION, NO_SCALE)
}

fn position_in(view: &dyn WorldView, node: usize) -> [f32; 3] {
    let world = view.world().unwrap();
    let entity = world.lookup_by_id(Uuid::parse_str(&node_id(node)).unwrap()).unwrap();
    let transform = world.get_component::<acacia_ecs::Transform3D>(entity).unwrap();
    transform.local_position().to_array()
}

#[test]
fn a_drag_its_commit_its_undo_and_its_redo_move_the_node_in_both_views() {
    let (mut session, views) = shown_session();
    let moved = preview(&mut session, 1, DRAGGED_TO);
    views.refresh(&mut session, &moved);
    views.assert_both_edited(&[&node_id(1)]);

    let committed = session.commit_node_transform(&node_id(1), START, NO_ROTATION, NO_SCALE);
    assert!(committed.is_success());
    views.render.refresh_editor(&mut session, &[EditorRefreshHint::World]);
    views.assert_both_reloaded();

    let undone = session.undo();
    views.refresh(&mut session, &undone);
    views.assert_both_edited(&[&node_id(1)]);
    let redone = session.redo();
    views.refresh(&mut session, &redone);
    views.assert_both_edited(&[&node_id(1)]);
    views.render.shutdown();
}

#[test]
fn a_cancelled_drag_moves_the_node_back() {
    let (mut session, views) = shown_session();
    for position in [DRAGGED_TO, START] {
        let moved = preview(&mut session, 1, position);
        views.refresh(&mut session, &moved);
        views.assert_both_edited(&[&node_id(1)]);
    }
    views.render.shutdown();
}

#[test]
fn nodes_moved_before_one_refresh_move_together() {
    let (mut session, views) = shown_session();
    preview(&mut session, 0, DRAGGED_TO);
    let moved = preview(&mut session, 2, DRAGGED_TO);
    views.refresh(&mut session, &moved);
    views.assert_both_edited(&[&node_id(0), &node_id(2)]);
    views.render.shutdown();
}

#[test]
fn a_field_edit_its_undo_and_its_redo_edit_the_node_in_both_views() {
    let (mut session, views) = shown_session();
    let edited = session.set_node_component_field(&node_id(2), "RenderLayers", "mask", "2");
    views.refresh(&mut session, &edited);
    views.assert_both_edited(&[&node_id(2)]);

    let undone = session.undo();
    views.refresh(&mut session, &undone);
    views.assert_both_edited(&[&node_id(2)]);
    let redone = session.redo();
    views.refresh(&mut session, &redone);
    views.assert_both_edited(&[&node_id(2)]);
    views.render.shutdown();
}

#[test]
fn a_rename_and_a_node_turned_off_edit_the_node_in_both_views_and_so_do_undo_and_redo() {
    type Edit = fn(&mut EditorSession) -> EditorCommandResult;
    let edits: [Edit; 2] = [
        |session| session.rename_node(&node_id(1), "Renamed"),
        |session| session.set_node_active(&node_id(1), false),
    ];
    for edit in edits {
        let (mut session, views) = shown_session();
        for step in [edit, EditorSession::undo, EditorSession::redo] {
            let edited = step(&mut session);
            views.refresh(&mut session, &edited);
            views.assert_both_edited(&[&node_id(1)]);
        }
        views.render.shutdown();
    }
}

#[test]
fn a_move_and_a_field_edit_before_one_refresh_show_together() {
    let (mut session, views) = shown_session();
    preview(&mut session, 0, DRAGGED_TO);
    let edited = session.set_node_component_field(&node_id(2), "RenderLayers", "mask", "2");
    views.refresh(&mut session, &edited);
    views.assert_both_edited(&[&node_id(0), &node_id(2)]);
    views.render.shutdown();
}

#[test]
fn a_change_of_what_nodes_there_are_or_have_loads_the_world_again() {
    type Edit = fn(&mut EditorSession) -> EditorCommandResult;
    let edits: [(&str, Edit); 4] = [
        ("a component added", |session| {
            session.attach_component_to_node(&node_id(1), "RenderLayers")
        }),
        ("a component removed", |session| {
            session.remove_component_from_node(&node_id(2), "RenderLayers")
        }),
        ("a node removed", |session| session.delete_nodes(&[&node_id(1)])),
        ("a node under another", |session| {
            session.reparent_node(&node_id(1), Some(&node_id(0)))
        }),
    ];
    for (name, edit) in edits {
        let (mut session, views) = shown_session();
        preview(&mut session, 1, DRAGGED_TO);
        let edited = edit(&mut session);
        let (undone, redone): (Edit, Edit) = (EditorSession::undo, EditorSession::redo);
        views.refresh(&mut session, &edited);
        assert_eq!(views.viewport.take(), (1, Vec::new()), "{name}");
        assert_eq!(views.game_view.take(), (1, Vec::new()), "{name}");
        for step in [undone, redone] {
            let replayed = step(&mut session);
            views.refresh(&mut session, &replayed);
            assert_eq!(views.viewport.take(), (1, Vec::new()), "the replay of {name}");
            assert_eq!(views.game_view.take(), (1, Vec::new()), "the replay of {name}");
        }
        views.render.shutdown();
    }
}

#[test]
fn an_edit_that_changes_no_node_loads_the_world_again() {
    let (mut session, views) = shown_session();
    views.render.refresh_editor(&mut session, &[EditorRefreshHint::World]);
    views.assert_both_reloaded();
    views.render.shutdown();
}

#[test]
fn a_move_either_view_refuses_loads_the_world_in_both() {
    for refusing in [|views: &Views| &views.viewport, |views: &Views| &views.game_view] as [fn(&Views) -> &Shown; 2] {
        let (mut session, views) = shown_session();
        refusing(&views).refuses.set(true);
        let moved = preview(&mut session, 1, DRAGGED_TO);
        views.refresh(&mut session, &moved);
        assert_eq!(views.viewport.reloads.get(), 1);
        assert_eq!(views.game_view.reloads.get(), 1);
        let shown = views.render.test_views();
        assert_eq!(position_in(&*shown.viewport, 1), DRAGGED_TO);
        assert_eq!(position_in(&*shown.game_view, 1), DRAGGED_TO);
        drop(shown);
        views.render.shutdown();
    }
}

#[test]
fn a_view_that_showed_something_else_loads_the_world_again() {
    type Alter = fn(&RenderCoordinator, &acacia_node::NodeFile);
    let alterations: [(&str, Alter); 6] = [
        ("a world loaded by the caller", |render, world| {
            render.reload_authoring_world(world).unwrap();
        }),
        ("a timeline preview", |render, world| {
            render.preview_world(world);
        }),
        ("reimported assets", |render, _| {
            render.refresh_imported_assets(&[], &[]).unwrap();
        }),
        ("a console command", |render, _| {
            render.execute_viewport_command("help");
        }),
        ("a caller with the view", |render, _| {
            render.with_viewport(|_| ()).unwrap();
        }),
        ("a world restored after Play", |render, world| {
            render.restore_play_world(world).unwrap();
        }),
    ];
    for (name, alter) in alterations {
        let (mut session, views) = shown_session();
        alter(&views.render, &session.to_node_file().unwrap());
        views.render.clear_timeline_scrub();
        views.viewport.take();
        views.game_view.take();
        let moved = preview(&mut session, 1, DRAGGED_TO);
        views.refresh(&mut session, &moved);
        assert_eq!(views.viewport.take(), (1, Vec::new()), "{name}");
        assert_eq!(views.game_view.take(), (1, Vec::new()), "{name}");
        views.render.shutdown();
    }
}

#[test]
fn a_game_view_frame_moves_what_moved_since_the_last_and_loads_anything_else() {
    let (mut session, views) = shown_session();
    let draw = |session: &EditorSession| {
        let mut state = views.render.state_mut();
        let state = &mut *state;
        let game_view = &mut *state.views.as_mut().unwrap().game_view;
        show_in_game_view(session, game_view, &mut state.shown.game_view)
    };
    draw(&session).unwrap();
    assert_eq!(views.game_view.take(), (0, vec![Vec::new()]));

    assert!(preview(&mut session, 2, DRAGGED_TO).is_success());
    draw(&session).unwrap();
    let moved = Uuid::parse_str(&node_id(2)).unwrap();
    assert_eq!(views.game_view.take(), (0, vec![vec![moved]]));

    let attached = session.attach_component_to_node(&node_id(1), "RenderLayers");
    assert!(attached.is_success(), "{}", attached.message);
    draw(&session).unwrap();
    assert_eq!(views.game_view.take(), (1, Vec::new()));

    views.game_view.refuses.set(true);
    draw(&session).unwrap();
    assert_eq!(views.game_view.take(), (1, Vec::new()));
    assert!(views.viewport.take().1.is_empty());
    views.render.shutdown();
}

#[test]
fn a_transform_that_is_not_a_number_moves_nothing() {
    let (mut session, views) = shown_session();
    let refused = preview(&mut session, 1, [f32::NAN, 0.0, 0.0]);
    assert!(!refused.is_success());
    views.render.refresh_editor(&mut session, &refused.refresh_hints);
    assert!(views.viewport.take().1.is_empty());
    assert!(views.game_view.take().1.is_empty());
    assert_eq!(position_in(&*views.render.test_views().viewport, 1), START);
    views.render.shutdown();
}

#[test]
fn a_world_that_holds_an_id_twice_is_reported_and_never_moved() {
    crate::initialize_editor_registry();
    let mut state = EditorState::default();
    state.new_world("assets/worlds/main.acacia");
    state.set_nodes(vec![
        Node::new(node_id(0), "First"),
        Node::new(node_id(1), "Second"),
        Node::new(node_id(1), "Second again"),
    ]);
    let mut session = EditorSession::from_state(state);
    let views = Views::new();
    for position in [START, DRAGGED_TO] {
        preview(&mut session, 1, position);
        let hints = views.render.refresh_editor(&mut session, &[EditorRefreshHint::World]);
        assert!(hints.contains(&EditorRefreshHint::Console), "{hints:?}");
    }
    assert!(views.viewport.take().1.is_empty());
    assert!(views.game_view.take().1.is_empty());
    views.render.shutdown();
}

#[test]
fn an_authored_drag_during_play_moves_no_view() {
    crate::initialize_editor_registry();
    let mut session = acacia_editor::test_play_backend::session(acacia_editor::test_play_backend::Backend::default());
    let node = session.snapshot().nodes[0].id.clone();
    let views = Views::new();
    views.render.refresh_editor(&mut session, &[EditorRefreshHint::World]);
    views.assert_both_reloaded();
    session.enter_play_mode().unwrap();
    session.set_node_transform_preview(&node, DRAGGED_TO, NO_ROTATION, NO_SCALE);
    views.render.refresh_editor(&mut session, &[EditorRefreshHint::World]);
    assert!(views.viewport.take().1.is_empty());
    assert!(views.game_view.take().1.is_empty());
    session.exit_play_mode().unwrap();
    views.render.shutdown();
}
