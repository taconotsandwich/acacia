use acacia_core::AssetId;
use acacia_ecs::{Component, World};
use acacia_graph_view::{GraphView, GraphViewer};
use acacia_loader::Handle;
use acacia_ui::{parse_ui_document, UICanvas, UIDocument};

/// Presentation surface paired with a [`acacia_graph_view::GraphViewer`] and a
/// normal [`UICanvas`] on the same entity.
///
/// Its document is generated and replaced only in memory. No caller-provided
/// markup or stylesheet enters the projection path.
pub struct GraphViewUi {
    document: Handle<UIDocument>,
    projected_markup: String,
    interactive: bool,
}

impl GraphViewUi {
    /// Create a runtime graph surface with selection, hover, and wheel zoom
    /// interaction enabled.
    pub fn new() -> Self {
        let document = Handle::new(AssetId::new());
        let loaded = document.set_loading()
            && document.set_loaded(parse_ui_document(
                r#"<main class="acacia-graph-view is-loading" aria-busy="true"></main>"#,
            ));
        debug_assert!(loaded, "new GraphView UI documents start unloaded");
        Self {
            document,
            projected_markup: String::new(),
            interactive: true,
        }
    }

    /// Bind the generated document to an ordinary Acacia UI canvas.
    ///
    /// The projection system also keeps this binding synchronized, so this is
    /// useful when constructing a surface before its first frame rather than a
    /// required maintenance call.
    pub fn bind_canvas(&self, canvas: &mut UICanvas) {
        canvas.document = self.document.clone();
    }

    pub(crate) fn document(&self) -> &Handle<UIDocument> {
        &self.document
    }

    /// Enable or disable native view-state interaction. Disabling interaction
    /// does not change programmatic pan, zoom, selection, hover, or telemetry.
    pub fn set_interactive(&mut self, interactive: bool) {
        self.interactive = interactive;
    }

    pub const fn interactive(&self) -> bool {
        self.interactive
    }

    pub(crate) fn projected_markup(&self) -> &str {
        &self.projected_markup
    }

    pub(crate) fn replace_projected_markup(&mut self, markup: String) -> bool {
        if self.projected_markup == markup {
            return false;
        }
        let document = parse_ui_document(&markup);
        let replaced = self.document.reload_with(document);
        debug_assert!(replaced, "GraphView UI document handle remains loaded");
        if replaced {
            self.projected_markup = markup;
        }
        replaced
    }
}

impl Default for GraphViewUi {
    fn default() -> Self {
        Self::new()
    }
}

impl Component for GraphViewUi {
    fn name() -> &'static str {
        "GraphViewUi"
    }
}

/// Convenient three-component runtime surface for code-created gameplay UI.
///
/// Authored scenes can use the `GraphViewer` node descriptor installed by the
/// plugin; this helper is the equivalent direct Rust path.
pub struct GraphViewUiBundle {
    pub graph_view: GraphViewer,
    pub surface: GraphViewUi,
    pub canvas: UICanvas,
}

impl GraphViewUiBundle {
    pub fn new(asset: Handle<GraphView>, mut canvas: UICanvas) -> Self {
        let surface = GraphViewUi::new();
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
