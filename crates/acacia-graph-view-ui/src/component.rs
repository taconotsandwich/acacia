use acacia_core::AssetId;
use acacia_ecs::{Component, World};
use acacia_graph_view::{GraphView, GraphViewer};
use acacia_loader::Handle;
use acacia_ui::dom::content_matches;
use acacia_ui::{DomTree, UICanvas, UIDocument};

use crate::projection::author_attribute;

/// Presentation surface paired with a [`acacia_graph_view::GraphViewer`] and a
/// normal [`UICanvas`] on the same entity.
///
/// Its document is generated and replaced only in memory. No caller-provided
/// markup or stylesheet enters the projection path.
pub struct GraphViewUi {
    document: Handle<UIDocument>,
    /// The nodes of the document currently on the handle, so a frame that
    /// projects to the same content does not remount the canvas.
    projected: DomTree,
    interactive: bool,
}

impl GraphViewUi {
    /// Create a runtime graph surface with selection, hover, and wheel zoom
    /// interaction enabled.
    pub fn new() -> Self {
        let projected = loading_dom();
        let document = Handle::new(AssetId::new());
        let loaded = document.set_loading()
            && document.set_loaded(UIDocument::new(projected.clone(), Vec::new()));
        debug_assert!(loaded, "new GraphView UI documents start unloaded");
        Self {
            document,
            projected,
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

    /// Put `document` on the handle unless it holds the same content already.
    /// Returns whether the handle changed.
    pub(crate) fn replace_projected_document(&mut self, document: UIDocument) -> bool {
        if content_matches(&self.projected, &document.dom) {
            return false;
        }
        let projected = document.dom.clone();
        let replaced = self.document.reload_with(document);
        debug_assert!(replaced, "GraphView UI document handle remains loaded");
        if replaced {
            self.projected = projected;
        }
        replaced
    }
}

/// The document a surface shows before its asset has loaded.
fn loading_dom() -> DomTree {
    let mut dom = DomTree::new();
    let root = dom.root;
    dom.node_mut(root).tag = "body".to_owned();
    let surface = dom.add_node(root, "main");
    let node = dom.node_mut(surface);
    node.classes.push("acacia-graph-view".to_owned());
    node.classes.push("is-loading".to_owned());
    author_attribute(node, "aria-busy", "true");
    dom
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
