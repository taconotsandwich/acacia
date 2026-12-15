use acacia_core::AssetId;
use acacia_ecs::{Component, ComponentClone, World};
use acacia_graph_view::{GraphView, GraphViewElementId, GraphViewer};
use acacia_loader::Handle;
use {acacia_ui_api::UiElementId, acacia_ui_core::CompiledUIDocument, acacia_ui_mount::UiCanvas};

#[derive(Clone)]
pub struct GraphViewUI {
    document: Handle<CompiledUIDocument>,
    pub(crate) identities: Vec<(UiElementId, GraphViewElementId)>,
    interactive: bool,
}

impl GraphViewUI {
    pub fn new() -> Self {
        let document = Handle::new(AssetId::new());
        let loaded = document.set_loading() && document.set_loaded(crate::projection::document().clone());
        debug_assert!(loaded);
        Self {
            document,
            identities: Vec::new(),
            interactive: true,
        }
    }
    pub fn bind_canvas(&self, canvas: &mut UiCanvas) {
        canvas.document = self.document.clone();
    }
    pub(crate) fn document(&self) -> &Handle<CompiledUIDocument> {
        &self.document
    }
    pub fn set_interactive(&mut self, interactive: bool) {
        self.interactive = interactive;
    }
    pub const fn interactive(&self) -> bool {
        self.interactive
    }
}

impl Default for GraphViewUI {
    fn default() -> Self {
        Self::new()
    }
}

impl Component for GraphViewUI {
    const CLONE: ComponentClone<Self> = ComponentClone::copy();

    fn name() -> &'static str {
        "GraphViewUI"
    }
}

/// Convenient three-component runtime surface for code-created gameplay UI.
///
/// Authored scenes can use the `GraphViewer` node descriptor installed by the
/// plugin; this helper is the equivalent direct Rust path.
pub struct GraphViewUIBundle {
    pub graph_view: GraphViewer,
    pub surface: GraphViewUI,
    pub canvas: UiCanvas,
}

impl GraphViewUIBundle {
    pub fn new(asset: Handle<GraphView>, mut canvas: UiCanvas) -> Self {
        let surface = GraphViewUI::new();
        surface.bind_canvas(&mut canvas);
        Self {
            graph_view: GraphViewer::new(asset),
            surface,
            canvas,
        }
    }

    /// Insert this surface on an existing entity.
    pub fn insert(self, world: &mut World, entity: acacia_core::Entity) {
        world.add_component(entity, self.graph_view);
        world.add_component(entity, self.surface);
        world.add_component(entity, self.canvas);
    }

    /// Spawn a new entity containing the immutable graph surface.
    pub fn spawn(self, world: &mut World) -> acacia_core::Entity {
        let entity = world.spawn();
        self.insert(world, entity);
        entity
    }
}
