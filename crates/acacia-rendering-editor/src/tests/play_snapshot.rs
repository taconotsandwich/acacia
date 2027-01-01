use acacia_core::engine::ToGlam;
use std::cell::RefCell;
use std::rc::Rc;

use crate::viewport::ViewportRenderer;
use acacia_ecs::Transform2D;
use acacia_editor::dock::controller::DockState;
use acacia_editor::play::PlaySessionState;
use acacia_editor::session::EditorSession;
use acacia_editor::test_play_backend::{Backend, session};
use acacia_editor_host::play_presentation::PlayPresentation;
use acacia_editor_host::render_coordinator::{RenderCoordinator, VisibleRenderers};
use acacia_editor_host::world_view::WorldView;
use acacia_editor_protocol::routes::PlayAction;
use acacia_node::{NodeData, NodeFile, NodeHeader, TransformData2D};
use glam::Vec2;
use uuid::Uuid;

fn render(node: Uuid) -> (RenderCoordinator, Rc<RefCell<Option<Vec2>>>) {
    let mut viewport = ViewportRenderer::new_without_gpu(1, 1);
    let observed = viewport.observe(move |view| {
        view.world()
            .and_then(|world| world.lookup_by_id(node))
            .map(|_| position(view, node))
    });
    let render = RenderCoordinator::new(
        Some(VisibleRenderers {
            viewport: Box::new(viewport),
            asset_preview: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
            game_view: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
        }),
        0,
    );
    (render, observed)
}

/// A world of 2D nodes, each at its position.
pub(super) fn world_2d(nodes: &[(Uuid, [f32; 2])]) -> NodeFile {
    NodeFile {
        header: NodeHeader {
            id: Uuid::new_v4(),
            name: "World".to_string(),
            format_version: acacia_node::NODE_FILE_FORMAT,
            settings: Default::default(),
        },
        nodes: nodes
            .iter()
            .map(|&(id, position)| NodeData {
                id,
                name: "Node2D".into(),
                order: 0,
                parent: None,
                dimension: Some("2d".into()),
                transform_3d: None,
                transform_2d: Some(TransformData2D {
                    position,
                    rotation: 0.0,
                    scale: [1.0, 1.0],
                }),
                components: acacia_binary::Table::new(),
                scripts: acacia_binary::Table::new(),
                refs: Default::default(),
                instance: None,
                overrides: None,
            })
            .collect(),
    }
}

/// Where the renderer's world puts the node.
pub(super) fn position(renderer: &dyn WorldView, id: Uuid) -> Vec2 {
    let world = renderer.world().expect("the rendering World View keeps a world");
    let entity = world.lookup_by_id(id).unwrap();
    let transform = world.get_component::<Transform2D>(entity).unwrap();
    transform.local_position().to_glam()
}

/// How many console entries name the node.
fn reports(session: &EditorSession, id: Uuid) -> usize {
    session
        .snapshot()
        .console_entries
        .iter()
        .filter(|entry| entry.message.contains(&id.to_string()))
        .count()
}

/// A step, as StepFrame and the toolbar's Step take one, shows the running
/// game's frame in the scene view and reports a node it cannot show once,
/// as a tick does, rather than failing the step.
#[test]
fn a_step_shows_the_known_nodes_and_reports_an_unknown_one_once() {
    let known = Uuid::new_v4();
    let unknown = Uuid::new_v4();
    let session = Rc::new(RefCell::new(session(Backend {
        live: Some(world_2d(&[(unknown, [1.0, 1.0]), (known, [4.0, 5.0])])),
        ..Backend::default()
    })));
    let (render, observed) = render(known);
    let dock = Rc::new(RefCell::new(DockState::new()));
    let play = PlayPresentation::new(&session, &render, &dock, &Rc::default());
    play.enter(None).unwrap();
    render.seed_play_world(&world_2d(&[(known, [0.0, 0.0])])).unwrap();
    play.pause().unwrap();

    let status = play
        .apply(None, PlayAction::Step)
        .expect("a node the editor cannot show does not fail the step");
    assert_eq!(status.state, PlaySessionState::Paused);
    assert_eq!(
        observed.borrow().expect("the known node is loaded"),
        Vec2::new(4.0, 5.0)
    );
    assert_eq!(reports(&session.borrow(), unknown), 1, "the skipped node is reported");
    play.step(None, 1).expect("the next step succeeds too");
    assert_eq!(
        reports(&session.borrow(), unknown),
        1,
        "the skipped node is reported once"
    );

    play.exit().unwrap();
    render.shutdown();
}
