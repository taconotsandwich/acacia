//! The terrain editor's point overlay in the editor shell.

use crate::editor_driver::{fixture_from, host_frame, managed_session_turn, run_until_idle};
use acacia_app::App;
use acacia_core::engine::ToGlam;
use acacia_editor::{
    session::EditorSession,
    state::{EditorState, Node, NodeDimension},
};
use acacia_editor_host::{
    editor_services::{EditorServiceInputs, EditorServices},
    managed_editor::{
        fixture::{build_fixture_assembly, managed_editor_dir},
        presentation::EditorDeclarationSnapshot,
    },
    session_thread::SessionThread,
    viewport_contract::ViewportViewMode,
    viewport_input::{WorldPointer, WorldPointerPhase},
};
use acacia_editor_protocol::viewport::ToolModifiers;
use acacia_editor_ui::authoring::EditorAuthoring;
use acacia_node::NodeComponent;
use acacia_rendering_editor::viewport::ViewportRenderer;
use acacia_spline::{Spline2D, SplineData, SplinePoint2D};
use acacia_terrain2d::{ShapePointStyle, Terrain2D};
use acacia_terrain2d_editor as _;
use acacia_ui_api::{
    UIActionModifiers, UIActionPayload, UIActionPayloadData, UIEventId, UIEventKey, UIEventPhase, UIPropertyId, UIValue,
};
use acacia_ui_mount::{UIActionQueueExt, UIActionSink, UIActionSource, UIDocumentStore};
use acacia_window::PRIMARY_WINDOW_ID;

fn pointer_frame(app: &mut App, position: [f32; 2], pressed: bool) {
    let mut frames = app.world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(PRIMARY_WINDOW_ID, position, if pressed { &["LeftButton"] } else { &[] });
    host_frame(app);
}

fn click_at(app: &mut App, position: [f32; 2]) {
    pointer_frame(app, position, true);
    pointer_frame(app, position, false);
    run_until_idle(app);
}

/// Give the window focus or take it away, as the platform reports either.
fn window_focus(app: &mut App, focused: bool) {
    app.world
        .resource_mut::<acacia_window::WindowInputFrames>()
        .ingest(&acacia_window::WindowEvent {
            id: PRIMARY_WINDOW_ID,
            kind: acacia_window::WindowEventKind::Focused(focused),
        });
}

fn type_field(app: &mut App, entity: acacia_core::Entity, source: &acacia_ui_mount::UIActionSource, value: &str) {
    UIDocumentStore::with_instance_mut(&mut app.world, entity, |world, document| {
        acacia_ui_mount::set_presentation_text(world, document, source.node, value).unwrap();
    })
    .unwrap();
    let mut queue = app.world.resource_mut::<acacia_events::EngineEventQueue>();
    queue.begin_frame();
    let mut stream = UIActionSink::new(&mut queue);
    assert!(stream.push(
        entity,
        source.clone(),
        acacia_core::WindowId::PRIMARY,
        acacia_ui_api::UIEventKey::input(acacia_ui_api::UIPropertyId::TEXT),
        acacia_ui_api::UIActionModifiers::NONE,
        acacia_ui_api::UIActionPayload::new(acacia_ui_api::UIActionPayloadData::Value(acacia_ui_api::UIValue::Text(
            value.to_owned()
        )))
    ));
    run_until_idle(app);
}

fn submit_field(app: &mut App, entity: acacia_core::Entity, source: acacia_ui_mount::UIActionSource) {
    finish_field(
        app,
        entity,
        source,
        acacia_ui_api::UIEventId::Submit.at(acacia_ui_api::UIEventPhase::End),
    );
}

fn finish_field(
    app: &mut App,
    entity: acacia_core::Entity,
    source: acacia_ui_mount::UIActionSource,
    key: acacia_ui_api::UIEventKey,
) {
    let mut stream = app.world.resource_mut::<acacia_events::EngineEventQueue>();
    stream.begin_frame();
    assert!(stream.push_ui_action(
        entity,
        source,
        acacia_core::WindowId::PRIMARY,
        key,
        acacia_ui_api::UIActionModifiers::NONE,
        acacia_ui_api::UIActionPayload::new(acacia_ui_api::UIActionPayloadData::Command(
            acacia_ui_api::UIActionCommand {
                action: acacia_ui_api::UIActionId::from_name("submit"),
                argument: None
            }
        ))
    ));
    run_until_idle(app);
}

const NODE: &str = "ef400d57-941b-48cb-b4e7-cd529d11c85a";
const PARENT: &str = "e1ecf2ee-f390-4a45-89c5-ddf810372d4a";
const OVERLAY: &str = "acacia.terrain2d.point";

/// One point of the terrain as the overlay edits it: the spline point and its style.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Point {
    point: SplinePoint2D,
    style: ShapePointStyle,
}

struct PointEditor {
    app: App,
    thread: SessionThread,
    _project: tempfile::TempDir,
    _build: tempfile::TempDir,
    assembly: std::path::PathBuf,
}

impl PointEditor {
    fn new() -> Self {
        crate::initialize_editor_registry();
        let project = tempfile::tempdir().unwrap();
        std::fs::write(
            project.path().join("point-editor.acaprj"),
            "[project]\n[engine.packages]\nenabled = [\"acacia-ui\", \"acacia-terrain2d\"]\n",
        )
        .unwrap();
        let build = tempfile::tempdir().unwrap();
        let assembly = build_fixture_assembly(
            &managed_editor_dir(),
            build.path(),
            &[("PointFixture.cs", "public static class PointFixture {}")],
        );
        let mut state = EditorState::default();
        state.set_project("Point editor", project.path().display().to_string(), "Loaded");
        state.set_component_manifest(acacia_editor_manifest::build_builtin_manifest().unwrap());
        state.new_world_with_root("assets/point.node", NodeDimension::D2);
        let mut terrain = Terrain2D::default();
        let points = [[-0.75, -0.75], [0.75, -0.75], [0.75, 0.75], [-0.75, 0.75]]
            .map(|position| SplinePoint2D {
                position: position.into(),
                ..SplinePoint2D::default()
            })
            .to_vec();
        let mut styles = vec![ShapePointStyle::default(); points.len()];
        styles[0].height = 2.25;
        terrain
            .set_spline(
                Spline2D::default().with_points(points).unwrap().with_closed(true),
                SplineData::new(styles),
            )
            .unwrap();
        let mut node =
            Node::new_with_dimension(NODE, "Terrain", NodeDimension::D2).with_transform_2d(Default::default());
        node.components.insert("Terrain2D".into(), terrain.encode_component());
        let parent = Node::new_with_dimension(PARENT, "Parent", NodeDimension::D2).with_transform_2d(
            acacia_node::TransformData2D {
                position: [0.2, -0.1],
                rotation: 0.3,
                scale: [1.3, 0.7],
            },
        );
        node.parent_id = Some(PARENT.into());
        state.set_nodes(vec![parent, node]);
        let thread = SessionThread::spawn_services(move || {
            let (_, logs) = acacia_console::LogCollector::channel();
            let mut viewport = ViewportRenderer::new_without_gpu(256, 256);
            viewport.set_view_mode(ViewportViewMode::D2);
            viewport.zoom_view(0.0);
            EditorServices::new(EditorServiceInputs {
                session: std::rc::Rc::new(std::cell::RefCell::new(EditorSession::from_state(state))),
                managed_editor: Default::default(),
                dock: acacia_editor::dock::controller::DockState::new(),
                world_views: Some(acacia_editor_host::world_view::WorldViews {
                    viewport: Box::new(viewport),
                    asset_preview: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
                    game_view: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
                    thumbnails: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
                }),
                logs,
            })
            .map(|services| {
                services.with_linked_editors(std::rc::Rc::new(acacia_editor_rs::LinkedEditorSession::default()))
            })
            .map_err(Into::into)
        })
        .unwrap();
        let (app, thread, _) = fixture_from(thread);
        let loaded_assembly = assembly.clone();
        thread
            .handle()
            .with_services(move |services| {
                services.reload_extensions(Some(&assembly)).unwrap();
                assert!(services.session().borrow_mut().select_node(NODE).is_success());
                assert!(
                    services
                        .session()
                        .borrow_mut()
                        .activate_tool("acacia.terrain2d.shape")
                        .is_success()
                );
                services.sync_active_tool();
                services.sync_viewport_overlays();
            })
            .unwrap();
        let mut editor = Self {
            app,
            thread,
            _project: project,
            _build: build,
            assembly: loaded_assembly,
        };
        editor.refresh();
        editor
    }

    fn refresh(&mut self) {
        let declarations = self
            .thread
            .handle()
            .with_services(|services| {
                services.sync_viewport_overlays();
                EditorDeclarationSnapshot::from_services(services)
            })
            .unwrap();
        self.app.world.resource_mut::<EditorAuthoring>().declarations = declarations;
        run_until_idle(&mut self.app);
    }

    fn select_point(&mut self, index: usize) {
        self.select_point_with_modifiers(index, ToolModifiers::default());
    }

    fn select_point_with_modifiers(&mut self, index: usize, modifiers: ToolModifiers) {
        let at = glam::Affine2::from_scale_angle_translation([1.3, 0.7].into(), 0.3, [0.2, -0.1].into())
            .transform_point2(self.points()[index].point.position.to_glam());
        self.thread
            .handle()
            .with_services(move |services| {
                let view = services.render().viewport_tool_view();
                let matrix = glam::Mat4::from_cols_array(&view.view_projection);
                let clip = matrix * at.extend(0.0).extend(1.0);
                let pixel = [
                    (clip.x / clip.w + 1.0) * view.size[0] * 0.5,
                    (1.0 - clip.y / clip.w) * view.size[1] * 0.5,
                ];
                for phase in [WorldPointerPhase::Down, WorldPointerPhase::Up] {
                    services.world_pointer(WorldPointer {
                        phase,
                        button: "left",
                        modifiers,
                        position: pixel,
                        buffer_position: pixel,
                    });
                }
            })
            .unwrap();
        self.refresh();
    }

    fn points(&self) -> Vec<Point> {
        let frame = self.thread.handle().read();
        let node = frame.snapshot.nodes.iter().find(|node| node.id == NODE).unwrap();
        let terrain = Terrain2D::decode_component(&node.components["Terrain2D"]).unwrap();
        terrain
            .spline()
            .points()
            .iter()
            .zip(terrain.point_styles().values())
            .map(|(&point, &style)| Point { point, style })
            .collect()
    }

    fn control(&self, id: &str) -> (acacia_core::Entity, UIActionSource) {
        let store = self.app.world.resource::<UIDocumentStore>();
        let (canvas, document) = store
            .iter()
            .find(|(_, doc)| doc.element_handle(&self.app.world, id).is_some())
            .unwrap_or_else(|| panic!("the point overlay must present {id}"));
        let element = document.element_handle(&self.app.world, id).unwrap();
        let node = document.resolve(&self.app.world, element).unwrap();
        (*canvas, UIActionSource::new(&self.app.world, document, node))
    }

    fn text(&self, id: &str) -> String {
        let (canvas, source) = self.control(id);
        let store = self.app.world.resource::<UIDocumentStore>();
        acacia_ui_mount::presentation_text(&self.app.world, store.get(canvas).unwrap(), source.node).unwrap()
    }

    fn clear_undo(&mut self) {
        let result = self
            .thread
            .handle()
            .dispatch(acacia_editor_protocol::EditorHostRequest::new(
                "Acacia.Editor.Session.Undo.Clear",
            ));
        assert!(result.is_success(), "{result:?}");
    }

    fn undo(&mut self) {
        assert!(
            self.thread
                .handle()
                .command(|session| session.undo())
                .unwrap()
                .is_success()
        );
        self.refresh();
    }
}

impl PointEditor {
    fn close(mut self) {
        self.app.shutdown().unwrap();
        self.thread.stop().unwrap();
    }
}

#[test]
fn point_overlay_edits_height_and_corner_of_the_selected_point() {
    let _turn = managed_session_turn();
    let mut editor = PointEditor::new();
    assert!(
        editor
            .app
            .world
            .resource::<EditorAuthoring>()
            .declarations
            .overlays
            .iter()
            .any(|overlay| overlay.id == OVERLAY),
        "the engine must declare its point overlay"
    );
    editor.select_point(0);
    assert_eq!(editor.text("point-height"), "2.25", "mount hydrates without a click");
    let before = editor.points();
    editor.clear_undo();
    let (canvas, source) = editor.control("point-height");
    type_field(&mut editor.app, canvas, &source, "3.5");
    assert_eq!(editor.points(), before, "a draft does not create a world edit");
    submit_field(&mut editor.app, canvas, source);
    assert_eq!(editor.points()[0].style.height, 3.5);
    assert_eq!(&editor.points()[1..], &before[1..]);
    editor.undo();
    assert_eq!(editor.points(), before);
    assert_eq!(editor.text("point-height"), "2.25");
    assert!(!editor.thread.handle().read().snapshot.can_undo);

    let (canvas, source) = editor.control("point-corner");
    let mut stream = editor.app.world.resource_mut::<acacia_events::EngineEventQueue>();
    stream.begin_frame();
    assert!(stream.push_ui_action(
        canvas,
        source,
        acacia_core::WindowId::PRIMARY,
        UIEventKey::change(UIPropertyId::VALUE),
        UIActionModifiers::NONE,
        UIActionPayload::new(UIActionPayloadData::Value(UIValue::Boolean(false)))
    ));
    run_until_idle(&mut editor.app);
    assert!(!editor.points()[0].style.corner);
    assert_eq!(&editor.points()[1..], &before[1..]);
    editor.undo();
    assert_eq!(editor.points(), before);
    assert!(!editor.thread.handle().read().snapshot.can_undo);
    editor.close();
}

#[path = "terrain_point_overlay/behavior.rs"]
mod behavior;
