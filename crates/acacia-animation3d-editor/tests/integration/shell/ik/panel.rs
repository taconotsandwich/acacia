//! A project with an imported rig and a saved animation graph, and the panel an
//! animator opens on it, driven by the pointer and the keyboard.

use super::super::skeletal_clip::rig;
use super::super::*;
use acacia_animation3d::graph::authoring::{
    ANIMATION_GRAPH_DOMAIN_VERSION, AnimationGraphDescriptorKeys as Keys, AnimationGraphSchema, animation_graph_domain,
};
use acacia_animation3d_editor::ik_authoring::IKPanelView;
use acacia_core::{Entity, VariableScope, Vector2};
use acacia_editor::session::EditorSession;
use acacia_graph::{
    ConnectionDecision, GraphDiagnostic, GraphDiagnostics, GraphDocument, GraphElementId, GraphId, GraphSchemaProvider,
    GraphSourceDocument, GraphValue, GraphVariable, NodeId, OpaqueTable, descriptor,
};
#[cfg(feature = "graph")]
use acacia_graph_editor::session::GraphEditing;
use acacia_graph_editor::session::schemas::{GraphConnectionProposal, GraphSchemaHookError, GraphSchemaHooks};

const SKELETON: &str = "acacia.animation3d.skeleton";
const GRAPH: &str = "assets/graphs/ik.acaciadata";

#[derive(Debug)]
struct AnimationHooks;

impl GraphSchemaHooks for AnimationHooks {
    fn connections(
        &self,
        graph: &GraphDocument,
        proposals: &[GraphConnectionProposal<'_>],
    ) -> Result<Vec<ConnectionDecision>, GraphSchemaHookError> {
        let schema = AnimationGraphSchema::new();
        Ok(proposals
            .iter()
            .map(|proposal| schema.connection_policy(graph, proposal.output, proposal.input))
            .collect())
    }

    fn validate(&self, _domain: &str, graph: &GraphDocument) -> Result<Vec<GraphDiagnostic>, GraphSchemaHookError> {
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
    /// The panel alone: nothing here draws the preview. A target dragged in the
    /// preview is driven in `acacia-editor-integration::animation3d_rendering3d::ik`, over the 3D renderer.
    pub fn new() -> Self {
        crate::initialize_editor_registry();
        let schema = AnimationGraphSchema::new().schema();
        let node = |key: &str| {
            let kind = schema.nodes.iter().find(|kind| kind.reference.key.as_str() == key);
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
        let mut document = GraphDocument::new(GraphId::new(), animation_graph_domain(), ANIMATION_GRAPH_DOMAIN_VERSION);
        document.nodes.extend([chain, body, foot]);
        document.variables.push(weight);
        let saved = GraphSourceDocument::from_graph(document).unwrap();
        let bytes = saved.source_bytes().to_vec();

        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("project");
        let thread = SessionThread::spawn(move || {
            EditorSession::create_project(&root, None).unwrap();
            let path = root.join("project.acaprj");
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
            session
                .graphs_mut()
                .replace_graph_schemas(vec![schema], Some(Box::new(AnimationHooks)));
            let snapshot = session.snapshot();
            let asset = snapshot.assets.iter().find(|asset| asset.path == GRAPH);
            assert!(session.select_asset(&asset.unwrap().id).is_success());
            assert!(session.graphs().graph_snapshot().is_some());
            session
        })
        .unwrap();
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
                session
                    .graphs_mut()
                    .select_graph_element(Some(GraphElementId::Node(node)), false);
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

    pub fn view(&self) -> IKPanelView {
        self.thread
            .handle()
            .read()
            .snapshot
            .extensions
            .get::<IKPanelView>()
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

    pub fn element(&self, id: &str) -> Entity {
        let store = self.app.world.resource::<UIDocumentStore>();
        let document = store.get(self.entity).unwrap();
        document
            .element_handle(&self.app.world, id)
            .unwrap_or_else(|| panic!("no element {id}"))
    }

    pub fn item(&self, view: &str, key: &str, local: &str) -> Option<Entity> {
        let store = self.app.world.resource::<UIDocumentStore>();
        let document = store.get(self.entity).unwrap();
        document.collection_item_handle(
            &self.app.world,
            document.element_handle(&self.app.world, view).unwrap(),
            &acacia_ui_mount::UISelectionKey::Text(key.into()),
            local,
        )
    }

    pub fn row(&self, path: &str, local: &str) -> Entity {
        self.item("ik-rows", path, local)
            .unwrap_or_else(|| panic!("no {local} in row {path}"))
    }

    pub fn rect(&self, element: Entity) -> [f32; 4] {
        let store = self.app.world.resource::<UIDocumentStore>();
        let document = store.get(self.entity).unwrap();
        let rect = acacia_ui_mount::presentation_element_rect(&self.app.world, document, element);
        let rect = rect.unwrap();
        [rect.x, rect.y, rect.width.get(), rect.height.get()]
    }

    pub fn center(&self, element: Entity) -> [f32; 2] {
        let [x, y, width, height] = self.rect(element);
        [x + width / 2.0, y + height / 2.0]
    }

    pub fn shown(&self, element: Entity) -> bool {
        let store = self.app.world.resource::<UIDocumentStore>();
        let document = store.get(self.entity).unwrap();
        acacia_ui_mount::presentation_element_rect(&self.app.world, document, element)
            .is_ok_and(|rect| rect.width.get() > 0.0 && rect.height.get() > 0.0)
    }

    pub fn text_of(&self, element: Entity) -> String {
        let store = self.app.world.resource::<UIDocumentStore>();
        acacia_ui_mount::presentation_text(&self.app.world, store.get(self.entity).unwrap(), element).unwrap()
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
        {
            let doc = acacia_ui_mount::engine::document_from_world(&mut self.app.world, self.entity);
            let element = doc.get_element(panel).unwrap();
            element.set_scroll_offset(Vector2::new(0.0, offset)).unwrap();
        }
        for _ in 0..8 {
            self.app.update();
        }
    }

    /// Scroll the panel until the control shows, and say where it is.
    fn reveal(&mut self, element: Entity) -> [f32; 2] {
        self.scroll_panel(0.0);
        let panel = self.element("ik-panel");
        let offset = self.rect(element)[1] - self.rect(panel)[1];
        self.scroll_panel(offset);
        self.center(element)
    }

    fn press_element(&mut self, element: Entity) {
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

    pub fn option(&self, value: &str) -> Option<Entity> {
        self.item("field-options", &format!("value\n{value}"), "field-option")
    }

    /// Choose a row of the open picker.
    pub fn choose(&mut self, value: &str) {
        let option = self.option(value).unwrap_or_else(|| panic!("no option {value}"));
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
            let store = self.app.world.resource::<UIDocumentStore>();
            let document = store.get(self.entity).unwrap();
            let node = document.resolve(&self.app.world, element).unwrap();
            acacia_ui_mount::UIActionSource::new(&self.app.world, document, node)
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

    /// Name the rig in the graph's settings, as the Graph panel's row does. The row
    /// is pressed in `acacia-editor-integration::graph_animation3d::ik`, where the Graph panel is mounted.
    pub fn choose_skeleton(&mut self) {
        let skeleton = self.skeleton();
        self.thread
            .handle()
            .with_session(move |session| {
                let (set, _) = session
                    .graphs_mut()
                    .set_graph_setting_by_text(Keys::PROPERTY_SKELETON, None, &skeleton);
                assert!(set.is_success(), "{}", set.message);
            })
            .unwrap();
        run_until_idle(&mut self.app);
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
        let Self { mut app, thread, .. } = self;
        app.shutdown().unwrap();
        thread.stop().unwrap();
    }
}
