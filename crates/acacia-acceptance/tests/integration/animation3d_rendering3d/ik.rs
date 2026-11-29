//! An inverse kinematics target dragged in the asset preview, which the 3D
//! renderer draws over live services, beside the panel that authors its chain.

use acacia_animation3d::graph::authoring::{
    ANIMATION_GRAPH_DOMAIN_VERSION, AnimationGraphDescriptorKeys as Keys, AnimationGraphSchema,
    animation_graph_domain,
};
use acacia_animation3d_editor::ik_authoring::IkPanelView;
use acacia_editor::{presentation::preview::AssetPreviewSelection, session::EditorSession};
use acacia_editor_host::{
    editor_services::{EditorServiceInputs, EditorServices},
    game_view_metrics::ViewportSurfaceMetrics,
    render_coordinator::surfaces::{
        AssetPreviewSurfaceDrive, GameViewSurfaceDrive, VisibleSurfaceDrive,
        WorldViewportSurfaceDrive,
    },
};
use acacia_graph::{
    GraphDocument, GraphElementId, GraphId, GraphSchemaProvider, GraphSourceDocument, GraphValue,
    GraphVariable, NodeId, OpaqueTable, VariableScope, descriptor,
};
use acacia_graph_editor::session::GraphEditing;
use acacia_rendering_editor::viewport::ViewportRenderer;
use acacia_ui_api::UiElementId;
use acacia_ui_script::UiPresentationCommands;
use std::{cell::RefCell, rc::Rc};

use super::*;

const SKELETON: &str = "acacia.animation3d.skeleton";
const GRAPH: &str = "assets/graphs/ik.acaciadata";

/// A project with an imported rig, `root` and `joint` one unit above it, and a
/// saved animation graph holding one node of each inverse kinematics kind, open
/// over live services that draw the preview and find what is under the pointer
/// in it.
struct Panel {
    temp: tempfile::TempDir,
    app: App,
    thread: SessionThread,
    entity: acacia_core::Entity,
    chain: NodeId,
    weight: acacia_graph::VariableId,
}

impl Panel {
    fn with_preview() -> Self {
        let schema = AnimationGraphSchema::new().schema();
        let node = |key: &str| {
            let kind = schema
                .nodes
                .iter()
                .find(|kind| kind.reference.key.as_str() == key);
            kind.unwrap().instantiate([0.0, 0.0], None).unwrap()
        };
        let chain = node(Keys::NODE_IK_CHAIN);
        let chain_id = chain.id;
        let weight = GraphVariable {
            id: acacia_graph::VariableId::new(),
            name: "weight".into(),
            data_type: descriptor(Keys::TYPE_FLOAT).unwrap(),
            scope: VariableScope::Input,
            default_value: Some(GraphValue::F64(1.0)),
            order: 0,
            extensions: OpaqueTable::new(),
        };
        let weight_id = weight.id;
        let mut document = GraphDocument::new(
            GraphId::new(),
            animation_graph_domain(),
            ANIMATION_GRAPH_DOMAIN_VERSION,
        );
        document.nodes.extend([
            chain,
            node(Keys::NODE_FULL_BODY_IK),
            node(Keys::NODE_FOOT_PLACEMENT),
        ]);
        document.variables.push(weight);
        let saved = GraphSourceDocument::from_graph(document).unwrap();
        let bytes = saved.source_bytes().to_vec();

        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("project");
        let thread = SessionThread::spawn_services(move || {
            let (_, logs) = acacia_console::LogCollector::channel();
            EditorServices::new(EditorServiceInputs {
                session: Rc::new(RefCell::new(open_session(&root, &bytes, schema))),
                managed_editor: Default::default(),
                dock: acacia_editor::dock::controller::DockState::new(),
                world_views: Some(acacia_editor_host::world_view::WorldViews {
                    viewport: Box::new(ViewportRenderer::new(1, 1)),
                    asset_preview: Box::new(ViewportRenderer::new(1, 1)),
                    game_view: Box::new(ViewportRenderer::new(1, 1)),
                    thumbnails: Box::new(ViewportRenderer::new(1, 1)),
                }),
                logs,
            })
        })
        .unwrap();
        let (mut app, thread, entity) = fixture_from(thread);
        show(&mut app, "viewport", "animation");
        run_until_idle(&mut app);
        Self {
            temp,
            app,
            thread,
            entity,
            chain: chain_id,
            weight: weight_id,
        }
    }

    fn select(&mut self, node: NodeId) {
        self.thread
            .handle()
            .with_session(move |session| {
                session
                    .graphs_mut()
                    .select_graph_element(Some(GraphElementId::Node(node)), false);
            })
            .unwrap();
        run_until_idle(&mut self.app);
    }

    /// Select `node`, and open the panel from the offer that brings up.
    fn open(&mut self, node: NodeId) {
        self.select(node);
        let offer = self.element("ik-edit");
        assert!(self.shown(offer));
        let point = self.center(offer);
        click_at(&mut self.app, point);
        run_until_idle(&mut self.app);
    }

    fn view(&self) -> IkPanelView {
        self.thread
            .handle()
            .read()
            .snapshot
            .extensions
            .get::<IkPanelView>()
            .cloned()
            .expect("the panel is open")
    }

    fn bytes(&self) -> Vec<u8> {
        std::fs::read(self.temp.path().join("project").join(GRAPH)).unwrap()
    }

    fn saved(&self) -> GraphDocument {
        let bytes = self.bytes();
        GraphSourceDocument::parse(&bytes).unwrap().graph().clone()
    }

    fn element(&self, id: &str) -> UiElementId {
        let store = self.app.world.resource::<UiDocumentStore>();
        let document = store.get(self.entity).unwrap();
        document
            .element_handle(id)
            .unwrap_or_else(|| panic!("no element {id}"))
    }

    fn item(&self, view: &str, key: &str, local: &str) -> Option<UiElementId> {
        let store = self.app.world.resource::<UiDocumentStore>();
        let document = store.get(self.entity).unwrap();
        document.collection_item_handle(
            document.element_handle(view).unwrap(),
            &acacia_ui_mount::UiSelectionKey::Text(key.into()),
            local,
        )
    }

    fn row(&self, path: &str, local: &str) -> UiElementId {
        self.item("ik-rows", path, local)
            .unwrap_or_else(|| panic!("no {local} in row {path}"))
    }

    fn rect(&self, element: UiElementId) -> [f32; 4] {
        rect(&self.app, self.entity, element)
    }

    fn center(&self, element: UiElementId) -> [f32; 2] {
        center(&self.app, self.entity, element)
    }

    fn shown(&self, element: UiElementId) -> bool {
        let store = self.app.world.resource::<UiDocumentStore>();
        let document = store.get(self.entity).unwrap();
        acacia_ui_mount::presentation_element_rect(&self.app.world, document, element)
            .is_ok_and(|rect| rect.width.get() > 0.0 && rect.height.get() > 0.0)
    }

    fn scroll_panel(&mut self, offset: f32) {
        let panel = self.element("ik-panel");
        self.app
            .world
            .resource_mut::<UiPresentationCommands>()
            .set_scroll_offset(panel, [0.0, offset]);
        for _ in 0..8 {
            self.app.update();
        }
    }

    /// Scroll the panel until the control shows, and say where it is.
    fn reveal(&mut self, element: UiElementId) -> [f32; 2] {
        self.scroll_panel(0.0);
        let panel = self.element("ik-panel");
        let offset = self.rect(element)[1] - self.rect(panel)[1];
        self.scroll_panel(offset);
        self.center(element)
    }

    fn press_element(&mut self, element: UiElementId) {
        let point = self.reveal(element);
        click_at(&mut self.app, point);
        pointer_frame(&mut self.app, [0.0, 0.0], false);
        run_until_idle(&mut self.app);
    }

    fn press(&mut self, id: &str) {
        self.press_element(self.element(id));
    }

    fn press_row(&mut self, path: &str, local: &str) {
        self.press_element(self.row(path, local));
    }

    /// Choose a row of the open picker.
    fn choose(&mut self, value: &str) {
        let option = self
            .item("field-options", &format!("value\n{value}"), "field-option")
            .unwrap_or_else(|| panic!("no option {value}"));
        let point = self.center(option);
        click_at(&mut self.app, point);
        pointer_frame(&mut self.app, [0.0, 0.0], false);
        run_until_idle(&mut self.app);
    }

    fn pick(&mut self, path: &str, value: &str) {
        self.press_row(path, "ik-pick");
        self.choose(value);
    }

    /// Name the rig in the graph's settings, as the Graph panel's row does.
    fn choose_skeleton(&mut self) {
        let skeleton = {
            let snapshot = self.thread.handle().read().snapshot;
            let asset = snapshot
                .assets
                .iter()
                .find(|asset| asset.kind == SKELETON && asset.path.contains("/rig."));
            asset.unwrap().id.clone()
        };
        self.thread
            .handle()
            .with_session(move |session| {
                let (set, _) = session.graphs_mut().set_graph_setting_by_text(
                    Keys::PROPERTY_SKELETON,
                    None,
                    &skeleton,
                );
                assert!(set.is_success(), "{}", set.message);
            })
            .unwrap();
        run_until_idle(&mut self.app);
    }

    /// A chain from `root` to `joint`, solving to a new target.
    fn author_chain(&mut self) {
        self.open(self.chain);
        self.choose_skeleton();
        let bones = Keys::PROPERTY_BONE_CHAIN;
        self.press_row(bones, "ik-add");
        self.press_row(bones, "ik-add");
        self.press_row(Keys::PROPERTY_TARGET_PARAM, "ik-new-variable");
        self.pick(Keys::PROPERTY_BLEND_WEIGHT, &self.weight.to_string());
    }

    fn undo(&mut self) {
        let undone = self.thread.handle().with_session(|session| session.undo());
        assert!(undone.unwrap().is_success());
        run_until_idle(&mut self.app);
    }

    fn finish(self) {
        let Self {
            mut app, thread, ..
        } = self;
        app.shutdown().unwrap();
        thread.stop().unwrap();
    }

    /// Show the preview beside the panel and draw it once at the size it measures,
    /// which the host's frame does for the running editor.
    fn show_preview(&mut self) {
        show(&mut self.app, "assets", "asset-preview");
        run_until_idle(&mut self.app);
        self.draw_preview();
    }

    fn draw_preview(&mut self) {
        let [_, _, width, height] = self.rect(self.element("asset-preview-input"));
        let surface = ViewportSurfaceMetrics {
            device_width: width.round() as u32,
            device_height: height.round() as u32,
        };
        self.thread
            .handle()
            .with_services(move |services| {
                let session = services.session().borrow();
                let published = session.snapshot();
                let selection = AssetPreviewSelection::from_snapshot(&published);
                services.render().request_asset_preview(3);
                let tick = services
                    .render()
                    .drive_visible_surfaces(VisibleSurfaceDrive {
                        world: WorldViewportSurfaceDrive {
                            session: &session,
                            published: &published,
                            visible: false,
                            surface: None,
                            scale: 1.0,
                            profiler_drives_render: false,
                            camera_flying: false,
                            fly_dir: Default::default(),
                            dt: 0.0,
                            preview_target: None,
                            live_frame: None,
                            live_snapshot_enabled: false,
                            playing: false,
                        },
                        asset_preview: AssetPreviewSurfaceDrive {
                            selection: &selection,
                            published: &published,
                            session: &session,
                            visible: true,
                            surface: Some(surface),
                            scale: 1.0,
                            preview_target: None,
                            playing: false,
                        },
                        game_view: GameViewSurfaceDrive {
                            session: &session,
                            visible: false,
                            render_surface: None,
                            playing: false,
                        },
                    });
                assert_eq!(tick.asset_preview_error, None);
            })
            .unwrap();
        run_until_idle(&mut self.app);
    }

    /// Where in the window the preview draws a world point.
    fn window_point(&mut self, world: [f32; 3]) -> [f32; 2] {
        self.draw_preview();
        let [x, y, ..] = self.rect(self.element("asset-preview-input"));
        let [px, py] = self
            .thread
            .handle()
            .with_services(move |services| services.render().asset_preview_screen_point(world))
            .unwrap()
            .expect("the point is in view");
        [x + px as f32, y + py as f32]
    }

    /// Press the pointer at `from`, drag it to `to`, and leave it held.
    fn drag(&mut self, from: [f32; 2], to: [f32; 2]) {
        pointer_frame(&mut self.app, from, false);
        pointer_frame(&mut self.app, from, true);
        pointer_frame(&mut self.app, to, true);
        run_until_idle(&mut self.app);
    }

    fn release(&mut self, at: [f32; 2]) {
        pointer_frame(&mut self.app, at, false);
        pointer_frame(&mut self.app, [0.0, 0.0], false);
        run_until_idle(&mut self.app);
    }
}

/// The project, with the rig imported and the graph selected under the domain's
/// schema, as the Animation Graph editor plugin installs it.
fn open_session(
    root: &std::path::Path,
    bytes: &[u8],
    schema: acacia_graph::GraphSchema,
) -> EditorSession {
    crate::initialize_editor_registry();
    EditorSession::create_project(root, None).unwrap();
    let path = root.join("acacia.toml");
    let mut manifest: toml::Table =
        toml::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let enabled = manifest["engine"]["packages"]["enabled"]
        .as_array_mut()
        .unwrap();
    for package in ["acacia-graph", "acacia-animation3d", "acacia-import-gltf"] {
        enabled.push(toml::Value::from(package));
    }
    std::fs::write(path, toml::to_string(&manifest).unwrap()).unwrap();
    let (_, mut session) = acacia_editor_host::project_init::open_project(root).unwrap();
    rig::write_rig(&root.join("assets"), "rig", 1.0);
    let registered = session.register_asset("assets/rig.gltf");
    assert!(registered.is_success(), "{registered:?}");
    let imported = session.import_asset("assets/rig.gltf");
    assert!(imported.is_success(), "{imported:?}");
    let source = root.join(GRAPH);
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    std::fs::write(source, bytes).unwrap();
    let registered = session.register_asset(GRAPH);
    assert!(registered.is_success(), "{registered:?}");
    session
        .graphs_mut()
        .replace_graph_schemas(vec![schema], Some(Box::new(AnimationHooks)));
    let snapshot = session.snapshot();
    let asset = snapshot.assets.iter().find(|asset| asset.path == GRAPH);
    assert!(session.select_asset(&asset.unwrap().id).is_success());
    assert!(session.graphs().graph_snapshot().is_some());
    session
}

fn as_f64(position: [f32; 3]) -> [f64; 3] {
    position.map(f64::from)
}

fn near(found: [f32; 2], expected: [f32; 2]) -> bool {
    (found[0] - expected[0]).abs() <= 2.0 && (found[1] - expected[1]).abs() <= 2.0
}

#[test]
fn a_target_drags_in_the_preview_and_stays_out_of_the_document_until_it_is_kept() {
    let mut panel = Panel::with_preview();
    panel.author_chain();
    panel.show_preview();
    let before = panel.bytes();
    let handle = panel.view().pose.unwrap().handles[0].clone();
    let rest = handle.position;

    let start = panel.window_point(rest);
    let end = [start[0] + 40.0, start[1] - 20.0];
    panel.drag(start, end);
    let view = panel.view();
    let moved = *view.moved.get(&handle.variable).expect("the drag took it");
    assert_ne!(moved, as_f64(rest));
    panel.release(end);
    assert_eq!(panel.bytes(), before, "a drag writes nothing");

    // It stands where the pointer let go, and the pose reached for it.
    let dragged = panel.view().pose.unwrap().handles[0].position;
    assert_eq!(dragged, moved.map(|axis| axis as f32));
    let reached = panel.window_point(dragged);
    assert!(near(reached, end), "{reached:?}, {end:?}");

    // A press away from every target orbits, and leaves the targets where they are.
    let away = [end[0] + 80.0, end[1] + 80.0];
    panel.drag(away, [away[0] + 30.0, away[1]]);
    panel.release([away[0] + 30.0, away[1]]);
    assert_eq!(panel.view().moved.get(&handle.variable), Some(&moved));
    let turned = panel.window_point(dragged);
    assert!(!near(turned, end), "the camera turned around the pose");

    // Escape puts a drag back where it took the target from.
    let start = panel.window_point(dragged);
    panel.drag(start, [start[0] - 30.0, start[1] + 30.0]);
    assert_ne!(panel.view().moved.get(&handle.variable), Some(&moved));
    viewport::keys(&mut panel.app, &[("Escape", true), ("Escape", false)]);
    run_until_idle(&mut panel.app);
    assert_eq!(panel.view().moved.get(&handle.variable), Some(&moved));
    panel.release(start);

    // Keeping writes the default as one step, which undo takes back.
    panel.press("ik-keep");
    assert!(panel.view().moved.is_empty());
    let saved = panel.saved();
    let variable = saved
        .variables
        .iter()
        .find(|found| found.id == handle.variable);
    assert_eq!(
        variable.unwrap().default_value,
        Some(GraphValue::Vec3(moved))
    );
    assert_eq!(panel.view().pose.unwrap().handles[0].position, dragged);
    panel.undo();
    assert_eq!(panel.bytes(), before);

    // Reset drops a move without a word to the document.
    let start = panel.window_point(rest);
    let end = [start[0] + 15.0, start[1]];
    panel.drag(start, end);
    panel.release(end);
    assert_eq!(panel.view().moved.len(), 1);
    panel.press("ik-reset");
    assert!(panel.view().moved.is_empty());
    assert_eq!(panel.bytes(), before);
    panel.finish();
}
