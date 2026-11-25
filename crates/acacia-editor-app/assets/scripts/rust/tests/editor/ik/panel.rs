//! A project with an imported rig and a saved animation graph, and the panel an
//! animator opens on it, driven by the pointer and the keyboard.

use super::super::skeletal_clip::rig;
use super::super::*;
use acacia_animation3d::graph::authoring::{
    ANIMATION_GRAPH_DOMAIN_VERSION, AnimationGraphDescriptorKeys as Keys, AnimationGraphSchema,
    animation_graph_domain,
};
use acacia_animation3d_editor::ik_authoring::IkPanelView;
use acacia_editor::{
    presentation::preview::AssetPreviewSelection,
    session::{EditorSession, GraphConnectionProposal, GraphSchemaHooks},
};
use acacia_editor_host::{
    editor_services::{EditorServiceInputs, EditorServices},
    game_view_metrics::ViewportSurfaceMetrics,
    render_coordinator::{
        VisibleRenderers,
        surfaces::{
            AssetPreviewSurfaceDrive, GameViewSurfaceDrive, VisibleSurfaceDrive,
            WorldViewportSurfaceDrive,
        },
    },
    viewport_contract::ViewportRenderer,
};
use acacia_editor_ui::dock::EditorDock;
use acacia_graph::{
    ConnectionDecision, GraphDiagnostic, GraphDiagnostics, GraphDocument, GraphElementId, GraphId,
    GraphSchemaProvider, GraphSourceDocument, GraphValue, GraphVariable, NodeId, OpaqueTable,
    VariableScope, descriptor,
};
use acacia_ui::script::UiPresentationCommands;
use acacia_ui_api::UiElementId;
use std::{cell::RefCell, rc::Rc};

type Session = Box<dyn FnOnce() -> EditorSession + Send>;

const SKELETON: &str = "acacia.animation3d.skeleton";
const GRAPH: &str = "assets/graphs/ik.acaciadata";

#[derive(Debug)]
struct AnimationHooks;

impl GraphSchemaHooks for AnimationHooks {
    fn connections(
        &self,
        graph: &GraphDocument,
        proposals: &[GraphConnectionProposal<'_>],
    ) -> Result<Vec<ConnectionDecision>, String> {
        let schema = AnimationGraphSchema::new();
        Ok(proposals
            .iter()
            .map(|proposal| schema.connection_policy(graph, proposal.output, proposal.input))
            .collect())
    }

    fn validate(
        &self,
        _domain: &str,
        graph: &GraphDocument,
    ) -> Result<Vec<GraphDiagnostic>, String> {
        let mut diagnostics = GraphDiagnostics::new();
        AnimationGraphSchema::new().validate(graph, &mut diagnostics);
        Ok(diagnostics.as_slice().to_vec())
    }
}

/// A project with an imported rig, `root` and `joint` one unit above it, and a
/// saved animation graph holding one node of each kind the tests open.
pub(super) struct Panel {
    pub temp: tempfile::TempDir,
    pub app: App,
    pub thread: SessionThread,
    pub entity: acacia_core::Entity,
    pub chain: NodeId,
    pub body: NodeId,
    pub foot: NodeId,
    pub weight: acacia_graph::VariableId,
}

impl Panel {
    /// The panel alone, as most of the editor's tests run it: nothing can draw the
    /// preview.
    pub fn new() -> Self {
        Self::build(|session| SessionThread::spawn(session).unwrap())
    }

    /// The panel over live services, which draw the preview and find what is under
    /// the pointer in it.
    pub fn with_preview() -> Self {
        Self::build(|session| {
            SessionThread::spawn_services(move || {
                let (_, logs) = acacia_console::LogCollector::channel();
                EditorServices::new(EditorServiceInputs {
                    session: Rc::new(RefCell::new(session())),
                    managed_editor: Default::default(),
                    dock: acacia_editor::dock::controller::DockState::new(),
                    renderers: VisibleRenderers {
                        viewport: ViewportRenderer::new(1, 1),
                        asset_preview: ViewportRenderer::new(1, 1),
                        game_view: ViewportRenderer::new(1, 1),
                    },
                    thumbnail_renderer: ViewportRenderer::new(1, 1),
                    logs,
                })
            })
            .unwrap()
        })
    }

    fn build(spawn: impl FnOnce(Session) -> SessionThread) -> Self {
        let schema = AnimationGraphSchema::new().schema();
        let node = |key: &str| {
            let kind = schema
                .nodes
                .iter()
                .find(|kind| kind.reference.key.as_str() == key);
            kind.unwrap().instantiate([0.0, 0.0], None).unwrap()
        };
        let (chain, body, foot) = (
            node(Keys::NODE_IK_CHAIN),
            node(Keys::NODE_FULL_BODY_IK),
            node(Keys::NODE_FOOT_PLACEMENT),
        );
        let (chain_id, body_id, foot_id) = (chain.id, body.id, foot.id);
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
        document.nodes.extend([chain, body, foot]);
        document.variables.push(weight);
        let saved = GraphSourceDocument::from_graph(document).unwrap();
        let bytes = saved.source_bytes().to_vec();

        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("project");
        let thread = spawn(Box::new(move || {
            EditorSession::create_project(&root, None).unwrap();
            let path = root.join("acacia.toml");
            let mut manifest = std::fs::read_to_string(&path)
                .unwrap()
                .parse::<toml_edit::DocumentMut>()
                .unwrap();
            for package in ["acacia-graph", "acacia-animation3d", "acacia-import-gltf"] {
                manifest["engine"]["packages"]["enabled"]
                    .as_array_mut()
                    .unwrap()
                    .push(package);
            }
            std::fs::write(path, manifest.to_string()).unwrap();
            let (_, mut session) = acacia_editor_host::project_init::open_project(&root).unwrap();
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
            session.replace_graph_schemas(vec![schema], Some(Box::new(AnimationHooks)));
            let snapshot = session.snapshot();
            let asset = snapshot.assets.iter().find(|asset| asset.path == GRAPH);
            assert!(session.select_asset(&asset.unwrap().id).is_success());
            assert!(session.graph_snapshot().is_some());
            session
        }));
        let (mut app, thread, entity) = fixture_from(thread);
        asset_preview::show(&mut app, "viewport", "animation");
        run_until_idle(&mut app);
        Self {
            temp,
            app,
            thread,
            entity,
            chain: chain_id,
            body: body_id,
            foot: foot_id,
            weight: weight_id,
        }
    }

    pub fn select(&mut self, node: NodeId) {
        self.thread
            .handle()
            .with_session(move |session| {
                session.select_graph_element(Some(GraphElementId::Node(node)), false);
            })
            .unwrap();
        run_until_idle(&mut self.app);
    }

    /// Select `node`, and open the panel from the offer that brings up.
    pub fn open(&mut self, node: NodeId) {
        self.select(node);
        let offer = self.element("ik-edit");
        assert!(self.shown(offer));
        let point = self.center(offer);
        click_at(&mut self.app, point);
        run_until_idle(&mut self.app);
    }

    pub fn view(&self) -> IkPanelView {
        self.thread
            .handle()
            .read()
            .snapshot
            .extensions
            .get::<IkPanelView>()
            .cloned()
            .expect("the panel is open")
    }

    pub fn source(&self) -> std::path::PathBuf {
        self.temp.path().join("project").join(GRAPH)
    }

    pub fn bytes(&self) -> Vec<u8> {
        std::fs::read(self.source()).unwrap()
    }

    pub fn saved(&self) -> GraphDocument {
        let bytes = self.bytes();
        GraphSourceDocument::parse(&bytes).unwrap().graph().clone()
    }

    pub fn element(&self, id: &str) -> UiElementId {
        let store = self.app.world.resource::<UiDocumentStore>();
        let document = store.get(self.entity).unwrap();
        document
            .element_handle(id)
            .unwrap_or_else(|| panic!("no element {id}"))
    }

    pub fn item(&self, view: &str, key: &str, local: &str) -> Option<UiElementId> {
        let store = self.app.world.resource::<UiDocumentStore>();
        let document = store.get(self.entity).unwrap();
        document.collection_item_handle(
            document.element_handle(view).unwrap(),
            &acacia_ui::UiSelectionKey::Text(key.into()),
            local,
        )
    }

    pub fn row(&self, path: &str, local: &str) -> UiElementId {
        self.item("ik-rows", path, local)
            .unwrap_or_else(|| panic!("no {local} in row {path}"))
    }

    pub fn rect(&self, element: UiElementId) -> [f32; 4] {
        let store = self.app.world.resource::<UiDocumentStore>();
        let document = store.get(self.entity).unwrap();
        let rect = acacia_ui::presentation_element_rect(&self.app.world, document, element);
        let rect = rect.unwrap();
        [rect.x, rect.y, rect.width.get(), rect.height.get()]
    }

    pub fn center(&self, element: UiElementId) -> [f32; 2] {
        let [x, y, width, height] = self.rect(element);
        [x + width / 2.0, y + height / 2.0]
    }

    pub fn shown(&self, element: UiElementId) -> bool {
        let store = self.app.world.resource::<UiDocumentStore>();
        let document = store.get(self.entity).unwrap();
        acacia_ui::presentation_element_rect(&self.app.world, document, element)
            .is_ok_and(|rect| rect.width.get() > 0.0 && rect.height.get() > 0.0)
    }

    pub fn text_of(&self, element: UiElementId) -> String {
        let store = self.app.world.resource::<UiDocumentStore>();
        acacia_ui::presentation_text(store.get(self.entity).unwrap(), element).unwrap()
    }

    pub fn text(&self, id: &str) -> String {
        self.text_of(self.element(id))
    }

    /// What the panel says is wrong, as it says it.
    pub fn issues(&self) -> Vec<String> {
        (0..)
            .map_while(|index| self.item("ik-issues", &index.to_string(), "ik-issue"))
            .map(|row| self.text_of(row))
            .collect()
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

    pub fn press(&mut self, id: &str) {
        self.press_element(self.element(id));
    }

    pub fn press_row(&mut self, path: &str, local: &str) {
        self.press_element(self.row(path, local));
    }

    pub fn option(&self, value: &str) -> Option<UiElementId> {
        self.item("field-options", &format!("value\n{value}"), "field-option")
    }

    /// Choose a row of the open picker.
    pub fn choose(&mut self, value: &str) {
        let option = self
            .option(value)
            .unwrap_or_else(|| panic!("no option {value}"));
        let point = self.center(option);
        click_at(&mut self.app, point);
        pointer_frame(&mut self.app, [0.0, 0.0], false);
        run_until_idle(&mut self.app);
    }

    pub fn pick(&mut self, path: &str, value: &str) {
        self.press_row(path, "ik-pick");
        self.choose(value);
    }

    /// Type into a row and press Enter.
    pub fn enter(&mut self, path: &str, value: &str) {
        let element = self.row(path, "ik-text");
        self.reveal(element);
        let source = {
            let store = self.app.world.resource::<UiDocumentStore>();
            let document = store.get(self.entity).unwrap();
            acacia_ui::UiActionSource::new(document, document.resolve(element).unwrap())
        };
        type_field(&mut self.app, self.entity, &source, value);
        submit_field(&mut self.app, self.entity, source);
        run_until_idle(&mut self.app);
    }

    pub fn value(&self, path: &str) -> String {
        let view = self.view();
        let row = view.rows.iter().find(|row| row.path == path);
        row.unwrap_or_else(|| panic!("no row {path}")).value.clone()
    }

    pub fn skeleton(&self) -> String {
        let snapshot = self.thread.handle().read().snapshot;
        let asset = snapshot
            .assets
            .iter()
            .find(|asset| asset.kind == SKELETON && asset.path.contains("/rig."));
        asset.unwrap().id.clone()
    }

    /// A control of the graph panel's row for the skeleton setting.
    pub fn skeleton_row(&self, local: &str) -> UiElementId {
        let key = format!("property:{}:{}", self.saved().id, Keys::PROPERTY_SKELETON);
        self.item("graph-settings", &key, local)
            .unwrap_or_else(|| panic!("no {local} in the settings row"))
    }

    /// Choose the rig from the row, with the graph panel showing.
    pub fn choose_skeleton_in_row(&mut self) {
        let skeleton = self.skeleton();
        let point = self.center(self.skeleton_row("graph-property-asset"));
        click_at(&mut self.app, point);
        pointer_frame(&mut self.app, [0.0, 0.0], false);
        run_until_idle(&mut self.app);
        self.choose(&skeleton);
    }

    /// Name the rig in the graph's settings, as the row does. Only a panel over live
    /// services has the row to press.
    pub fn choose_skeleton(&mut self) {
        let skeleton = self.skeleton();
        self.thread
            .handle()
            .with_session(move |session| {
                let (set, _) =
                    session.set_graph_setting_by_text(Keys::PROPERTY_SKELETON, None, &skeleton);
                assert!(set.is_success(), "{}", set.message);
            })
            .unwrap();
        run_until_idle(&mut self.app);
    }

    /// The dock leaf with `panel` among its tabs.
    fn leaf_of(&self, panel: &str) -> usize {
        let dock = self.app.world.resource::<EditorDock>();
        let leaves = &dock.frames.get(&0).unwrap().leaves;
        leaves
            .iter()
            .position(|leaf| leaf.tabs.iter().any(|tab| tab.panel_id == panel))
            .unwrap()
    }

    /// Show the graph over the panel, in the leaves the default dock gives them.
    pub fn show_graph_over_panel(&mut self) {
        assert_ne!(self.leaf_of("graph"), self.leaf_of("animation"));
        asset_preview::show(&mut self.app, "animation", "graph");
        asset_preview::show(&mut self.app, "assets", "animation");
    }

    /// A chain from `root` to `joint`, solving to a new target.
    pub fn author_chain(&mut self) {
        self.open(self.chain);
        self.choose_skeleton();
        let bones = Keys::PROPERTY_BONE_CHAIN;
        self.press_row(bones, "ik-add");
        self.press_row(bones, "ik-add");
        self.press_row(Keys::PROPERTY_TARGET_PARAM, "ik-new-variable");
        self.pick(Keys::PROPERTY_BLEND_WEIGHT, &self.weight.to_string());
    }

    pub fn undo(&mut self) {
        let undone = self.thread.handle().with_session(|session| session.undo());
        assert!(undone.unwrap().is_success());
        run_until_idle(&mut self.app);
    }

    pub fn finish(self) {
        let Self {
            mut app, thread, ..
        } = self;
        app.shutdown().unwrap();
        thread.stop().unwrap();
    }

    /// Show the preview beside the panel and draw it once at the size it measures,
    /// which the host's frame does for the running editor.
    pub fn show_preview(&mut self) {
        asset_preview::show(&mut self.app, "assets", "asset-preview");
        run_until_idle(&mut self.app);
        self.draw_preview();
    }

    pub fn draw_preview(&mut self) {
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
    pub fn window_point(&mut self, world: [f32; 3]) -> [f32; 2] {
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
    pub fn drag(&mut self, from: [f32; 2], to: [f32; 2]) {
        pointer_frame(&mut self.app, from, false);
        pointer_frame(&mut self.app, from, true);
        pointer_frame(&mut self.app, to, true);
        run_until_idle(&mut self.app);
    }

    pub fn release(&mut self, at: [f32; 2]) {
        pointer_frame(&mut self.app, at, false);
        pointer_frame(&mut self.app, [0.0, 0.0], false);
        run_until_idle(&mut self.app);
    }
}
