use std::cell::RefCell;
use std::rc::Rc;

use crate::play_presentation::PlayPresentation;
use crate::render_coordinator::{RenderCoordinator, VisibleRenderers};
use crate::test_play_backend::{session, Backend};
use crate::viewport::{gpu_ready_or_skip, ViewportRenderer};
use acacia_ecs::LocalTransform2D;
use acacia_editor::dock::controller::DockState;
use acacia_editor::play::PlaySessionState;
use acacia_editor::session::EditorSession;
use acacia_editor_protocol::routes::PlayAction;
use acacia_node::{NodeData, NodeFile, NodeHeader, TransformData2D};
use glam::Vec2;
use uuid::Uuid;

fn render() -> RenderCoordinator {
    RenderCoordinator::new(
        VisibleRenderers {
            viewport: ViewportRenderer::new(1, 1),
            asset_preview: ViewportRenderer::new(1, 1),
            game_view: ViewportRenderer::new(1, 1),
        },
        0,
    )
}

/// A world of 2D nodes, each at its position.
fn world_2d(nodes: &[(Uuid, [f32; 2])]) -> NodeFile {
    NodeFile {
        header: NodeHeader {
            id: Uuid::new_v4(),
            name: "World".to_string(),
            format_version: 1,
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
fn position(renderer: &ViewportRenderer, id: Uuid) -> Vec2 {
    let world = &renderer.app.world;
    let entity = world.lookup_by_id(id).unwrap();
    let transform = world.get_component::<LocalTransform2D>(entity).unwrap();
    transform.position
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

#[test]
fn a_game_view_capture_shows_the_known_nodes_and_reports_an_unknown_one_once() {
    let known = Uuid::new_v4();
    let unknown = Uuid::new_v4();
    let mut session = session(Backend {
        live: Some(world_2d(&[(unknown, [1.0, 1.0]), (known, [4.0, 5.0])])),
        ..Backend::default()
    });
    session.enter_play_mode().unwrap();
    let render = render();
    if !gpu_ready_or_skip(render.state().game_view.gpu_ready()) {
        render.shutdown();
        return;
    }
    render
        .seed_play_world(&world_2d(&[(known, [0.0, 0.0])]))
        .unwrap();

    let (_, width, height) = render
        .capture_session_game_view(&mut session, Some(64), Some(36))
        .expect("a node the view cannot show does not fail the capture");
    assert_eq!((width, height), (64, 36));
    assert_eq!(
        position(&render.state().game_view, known),
        Vec2::new(4.0, 5.0)
    );
    assert_eq!(
        reports(&session, unknown),
        1,
        "the skipped node is reported"
    );
    render
        .capture_session_game_view(&mut session, Some(64), Some(36))
        .expect("the next capture succeeds too");
    assert_eq!(
        reports(&session, unknown),
        1,
        "the skipped node is reported once"
    );

    session.exit_play_mode().unwrap();
    render.shutdown();
}

/// A step, as StepFrame and the toolbar's Step take one, shows the running
/// game's frame on both play surfaces and reports a node they cannot show
/// once, as a tick does, rather than failing the step.
#[test]
fn a_step_shows_the_known_nodes_and_reports_an_unknown_one_once() {
    let known = Uuid::new_v4();
    let unknown = Uuid::new_v4();
    let session = Rc::new(RefCell::new(session(Backend {
        live: Some(world_2d(&[(unknown, [1.0, 1.0]), (known, [4.0, 5.0])])),
        ..Backend::default()
    })));
    let render = render();
    let dock = Rc::new(RefCell::new(DockState::new()));
    let play = PlayPresentation::new(&session, &render, &dock, &Rc::default());
    play.enter(None).unwrap();
    render
        .seed_play_world(&world_2d(&[(known, [0.0, 0.0])]))
        .unwrap();
    play.pause().unwrap();

    let status = play
        .apply(None, PlayAction::Step)
        .expect("a node the editor cannot show does not fail the step");
    assert_eq!(status.state, PlaySessionState::Paused);
    assert_eq!(
        position(&render.state().viewport, known),
        Vec2::new(4.0, 5.0)
    );
    assert_eq!(
        position(&render.state().game_view, known),
        Vec2::new(4.0, 5.0)
    );
    assert_eq!(
        reports(&session.borrow(), unknown),
        1,
        "the skipped node is reported"
    );
    play.step(None, 1).expect("the next step succeeds too");
    assert_eq!(
        reports(&session.borrow(), unknown),
        1,
        "the skipped node is reported once"
    );

    play.exit().unwrap();
    render.shutdown();
}
