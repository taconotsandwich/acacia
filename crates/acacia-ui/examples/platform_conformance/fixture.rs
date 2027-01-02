use acacia_app::{App, FrameExecution, SortLayer, SortOrder};
use acacia_core::{AssetId, Entity, Vector2, WindowId};
use acacia_ecs::Borrow;
use acacia_loader::{
    Handle,
    loader::{AssetLoader, LoadContext},
};
use acacia_ui_mount::UIActionQueueExt;
use acacia_ui_mount::engine::UICanvasDocumentHandle;
use acacia_window::{
    PRIMARY_WINDOW_ID, WindowAccessibility, WindowAccessibilityNodeId, WindowAccessibilityRequest,
    WindowAccessibilityUpdate, WindowCommand, WindowCommands, WindowEvent, WindowEventKind, WindowInputFrames,
    WindowState, Windows,
};
use {
    acacia_node::{NodeAsset, NodeAssetLoader},
    acacia_ui::UIPlugin,
    acacia_ui_mount::{
        CanvasScaleMode, CanvasScreenMatchMode, MountedUIInstance, RenderMode, UIActionRecord, UICanvas,
        UIDocumentStore,
    },
};

pub const SECONDARY: WindowId = acacia_core::engine::window_id_from_raw(2);
const MARKUP: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
body { display: flex; flex-direction: column; }
input { box-sizing: border-box; width: 200px; height: 32px; }
button, #toggle { width: 100px; height: 32px; }
</style></head><body>
<input id="field" aria-label="Name" type="text">
<button id="first" aria-label="First" command="--first"></button>
<button id="second" aria-label="Second" command="--second"></button>
<input id="toggle" type="checkbox" aria-label="Enabled">
</body></html>"#;

pub struct Fixture {
    pub app: App,
    pub primary: Entity,
    pub secondary: Entity,
    pub scale: f32,
    document: Handle<NodeAsset>,
}

impl Fixture {
    pub fn new(scale: f32) -> Self {
        let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[]).unwrap();
        let compiled = acacia_ui_compiler::compile_ui_document("conformance/platform.html", MARKUP, &manifest).unwrap();
        let bytes = acacia_node::binary::write::write_binary(acacia_node::engine::node_asset_file(&compiled)).unwrap();
        let asset_id = AssetId::new();
        let loaded = NodeAssetLoader.load(&bytes, &mut LoadContext::new(asset_id)).unwrap();
        assert_eq!(
            acacia_node::engine::node_asset_file(&loaded).nodes.len(),
            acacia_node::engine::node_asset_file(&compiled).nodes.len()
        );
        let document = Handle::new(asset_id);
        assert!(acacia_loader::engine::handle_set_loading(&document));
        assert!(acacia_loader::engine::handle_set_loaded(&document, loaded));

        let mut app = App::new();
        let primary = WindowState {
            width: 320,
            height: 240,
            ..WindowState::default()
        };
        let mut windows = Windows::from_primary(primary.clone());
        windows.insert(WindowState {
            id: SECONDARY,
            width: (320.0 * scale) as u32,
            height: (240.0 * scale) as u32,
            scale_factor: f64::from(scale),
            ..WindowState::default()
        });
        app.add_resource(primary);
        app.add_resource(windows);
        app.add_resource(WindowCommands::default());
        app.add_plugin(acacia_input::InputPlugin);
        app.add_plugin(UIPlugin);
        let primary = app.world.spawn();
        let secondary = app.world.spawn();
        app.world
            .add_component(primary, canvas(document.clone(), PRIMARY_WINDOW_ID));
        app.world.add_component(secondary, canvas(document.clone(), SECONDARY));
        let mut fixture = Self {
            app,
            primary,
            secondary,
            scale,
            document,
        };
        fixture.frame(&[
            (PRIMARY_WINDOW_ID, WindowEventKind::Focused(true)),
            (SECONDARY, WindowEventKind::Focused(true)),
        ]);
        assert!(fixture.app.world.resource::<UIDocumentStore>().contains(primary));
        assert!(fixture.app.world.resource::<UIDocumentStore>().contains(secondary));
        fixture
    }

    pub fn state(&self) -> Borrow<'_, MountedUIInstance> {
        Borrow::map(self.app.world.resource::<UIDocumentStore>(), |store| {
            store.get(self.secondary).unwrap()
        })
    }

    pub fn handle(&self, name: &str) -> Entity {
        self.state().element_handle(&self.app.world, name).unwrap()
    }

    pub fn text(&self) -> String {
        self.state()
            .read_text(&self.app.world, self.handle("field"))
            .unwrap()
            .unwrap_or_default()
    }

    pub fn assert_primary_untouched(&self) {
        let store = self.app.world.resource::<UIDocumentStore>();
        let primary = store.get(self.primary).unwrap();
        assert!(primary.focused_node.is_none());
        assert_eq!(
            primary
                .read_text(
                    &self.app.world,
                    primary.element_handle(&self.app.world, "field").unwrap()
                )
                .unwrap(),
            None
        );
    }

    pub fn frame(&mut self, events: &[(WindowId, WindowEventKind)]) {
        let mut frames = self.app.world.resource_mut::<WindowInputFrames>();
        frames.begin_frame();
        for (id, kind) in events {
            frames.ingest(&WindowEvent {
                id: *id,
                kind: kind.clone(),
            });
        }
        self.app.run_frame(FrameExecution::UpdateOnly);
    }

    pub fn key(&mut self, key: &str, pressed: bool) {
        self.frame(&[(
            SECONDARY,
            WindowEventKind::KeyboardInput {
                control_path: format!("Keyboard/{key}"),
                pressed,
            },
        )]);
    }

    pub fn tap(&mut self, key: &str) {
        self.key(key, true);
        self.key(key, false);
    }

    pub fn chord(&mut self, key: &str) {
        let accelerator = if cfg!(target_os = "macos") {
            "MetaLeft"
        } else {
            "ControlLeft"
        };
        self.key(accelerator, true);
        self.tap(key);
        self.key(accelerator, false);
    }

    pub fn accessibility_id(&self, name: &str) -> WindowAccessibilityNodeId {
        let handle = self.handle(name);
        let store = self.app.world.resource::<UIDocumentStore>();
        acacia_ui_mount::systems::accessibility::accessibility_node_id(&store, handle).unwrap()
    }

    pub fn ask(&mut self, name: &str, request: WindowAccessibilityRequest) {
        let target = self.accessibility_id(name);
        self.app
            .world
            .resource_mut::<WindowAccessibility>()
            .request(SECONDARY, target, request);
        self.frame(&[]);
    }

    pub fn platform(&mut self) -> WindowAccessibilityUpdate {
        let mut exchange = self.app.world.resource_mut::<WindowAccessibility>();
        exchange.resend(SECONDARY);
        exchange.take_update(SECONDARY).unwrap()
    }

    pub fn physical_center(&self, name: &str) -> [f32; 2] {
        let rect =
            acacia_ui_mount::presentation_element_rect(&self.app.world, &self.state(), self.handle(name)).unwrap();
        [
            (rect.x + rect.width.get() * 0.5) * self.scale,
            (rect.y + rect.height.get() * 0.5) * self.scale,
        ]
    }

    pub fn actions(&self) -> Vec<UIActionRecord> {
        self.app
            .world
            .resource::<acacia_events::EngineEventQueue>()
            .current_frame_ui_actions()
    }

    pub fn commands(&mut self) -> Vec<WindowCommand> {
        std::mem::take(&mut self.app.world.resource_mut::<WindowCommands>().queue)
    }

    pub fn remount(&mut self) {
        self.app
            .world
            .add_component(self.secondary, canvas(self.document.clone(), SECONDARY));
        self.frame(&[]);
    }
}

fn canvas(document: Handle<NodeAsset>, target_window: WindowId) -> UICanvas {
    UICanvas::default()
        .with_document_id_handle(document)
        .with_target_window(target_window)
        .with_mode(RenderMode::ScreenSpaceOverlay)
        .with_scale_mode(CanvasScaleMode::ConstantPixelSize)
        .with_sort_layer(SortLayer::new(1))
        .with_sort_order(SortOrder::new(0))
        .with_reference_resolution(Vector2::new(320.0, 240.0))
        .with_screen_match_mode(CanvasScreenMatchMode::MatchWidthOrHeight)
        .with_match_width_or_height(0.5)
        .with_pixels_per_unit(100.0)
        .with_world_size(Vector2::new(1.0, 1.0))
        .with_depth_test(false)
        .with_face_camera(false)
}
