use acacia_ui_api::{UiPropertyId, UiStateId};
use acacia_ui_layout::DirtyFlags;
use acacia_ui_paint::UiImageSource;
use acacia_ui_style::{Color, ComputedStyle, Declaration, PseudoState};

use super::MountedSelection;

/// One node's mounted state.
///
/// Everything here is derived or runtime state. The authored node it belongs to
/// -- tag, id, authored classes, authored attributes, inline style, topology --
/// stays in the shared document and is never written.
#[derive(Clone, Debug)]
pub struct MountedNode {
    /// Stable record identity on a projected template root.
    pub(crate) item_key: Option<super::UiSelectionKey>,
    /// The logical level of a projected tree row, rooted at zero.
    pub(crate) item_depth: Option<u32>,
    pub(crate) item_expanded: Option<bool>,
    pub(crate) table_sort: Option<bool>,
    /// What must be recomputed for this node before the next frame.
    pub dirty: DirtyFlags,
    /// Interaction state the selector engine reads for `:hover`/`:active`/
    /// `:focus`.
    pub pseudo_state: PseudoState,
    /// The style the cascade resolved for this node.
    pub computed_style: ComputedStyle,
    pub(crate) structural_matches: acacia_ui_style::StructuralMatches,
    /// The layout node this node owns in the canvas's layout tree.
    pub taffy_node: Option<taffy::NodeId>,
    /// How far this node has scrolled its own content.
    pub scroll_offset: [f32; 2],
    /// Unscrolled content extent, shared by input, paint and readback until
    /// geometry or clipping changes.
    pub(crate) scroll_extent: std::sync::OnceLock<[f32; 2]>,
    /// The bar of this box a pointer is on or is holding, which is drawn
    /// hovered, and the button of it the pointer is on or holding down.
    pub(crate) scrollbar_hover: Option<crate::systems::scroll::bar::BarHover>,
    /// Where each of this box's bars has got to on its way to the look its
    /// state asks for, by axis, while its `scrollbar-transition` eases any
    /// part of it. `None` for every box whose bars jump.
    pub(crate) scrollbar_motion: Option<Box<crate::systems::scroll::bar::BarMotions>>,
    /// Full derived row extent, including rows outside the mounted viewport.
    pub(crate) virtual_extent: Option<f32>,
    /// The box a `@container` rule written under this node reads, as the last
    /// layout measured it, or `None` while this node is not a query container.
    pub container: Option<acacia_ui_style::ContainerBox>,
    /// Attribute values written at runtime, shadowing the authored ones.
    pub(crate) values: Vec<(String, String)>,
    /// Text written at runtime. On a text node it replaces that node's authored
    /// text; on an element it is the text of a writable slot the document holds
    /// no text node for.
    pub(crate) text: Option<String>,
    /// The runtime class list, or `None` while it is still the authored one.
    pub(crate) classes: Option<Vec<String>>,
    /// The custom presentation states set on this node, by the identifiers the
    /// one interned store handed out, in ascending order. A document never
    /// authors one: a state exists because a runtime surface set it.
    pub(crate) custom_states: Vec<UiStateId>,
    /// Style overrides written at runtime, in write order.
    pub(crate) presentation: Vec<Declaration>,
    pub(crate) immediate_styles: Vec<UiPropertyId>,
    pub(crate) presentation_reservations: Vec<(UiPropertyId, std::sync::Weak<()>)>,
    /// The dynamic image source a package attached to this element, when one
    /// is attached. Paint draws it as replaced content over the background,
    /// so an element a package feeds frames to needs no CSS at all.
    pub(crate) image_source: Option<UiImageSource>,
    pub(crate) image_placement: Option<acacia_ui_paint::UiImagePlacement>,
    /// What a script drew into this `<ui-draw>` element, when it drew anything.
    pub(crate) draw_list: Option<Box<crate::presentation::DrawList>>,
    /// The vector image this `<img>`'s `src` names, while it names one.
    pub(crate) vector_image: Option<Box<VectorImageSource>>,
    /// Whether the runtime shows this node. The presentation surface's own
    /// gate: closing it forces `display: none` when styles resolve, so layout,
    /// paint, hit-testing and semantics all honour it without a second model of
    /// what is showing. Opening it removes the gate and nothing else -- a node
    /// the author hid stays hidden.
    pub(crate) visible: bool,
    /// What this node has selected, for an element that selects.
    pub(crate) selection: MountedSelection,
    pub(crate) select: crate::systems::controls::select::SelectInteraction,
    /// What a `::selection` rule says the selected run of this node's text is
    /// drawn in, or `None` while no rule says anything about it. It is a style
    /// of a fragment rather than of a node: it has no box and no place in the
    /// tree, and it is stored here only because the fragment is part of what
    /// this node paints.
    pub(crate) selection_style: Option<SelectionStyle>,
    /// The runs of a text field's value a script put a class on, by source
    /// bytes of the value they were put on, sorted and apart. An edit does not
    /// move them: the script that put them there puts them again, and until it
    /// does they are clamped to the value the field holds.
    pub(crate) text_ranges: Vec<acacia_ui_text::ClassedRange>,
}

/// How the selected run of one element's text is drawn.
///
/// Only what an author actually wrote is kept. A `background` nobody declared
/// leaves the runtime's own highlight in place, and a `color` nobody declared
/// leaves the selected glyphs the colour the rest of the text is drawn in, so
/// a rule that says one thing changes exactly that one thing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SelectionStyle {
    /// The fill drawn behind the selected run.
    pub(crate) background: Option<Color>,
    /// The colour the selected glyphs are drawn in.
    pub(crate) color: Option<Color>,
}

/// The vector image an `<img>` shows: the asset key its `src` names, the
/// handle that key loaded, and the drawing paint last filled from it.
#[derive(Clone, Debug)]
pub(crate) struct VectorImageSource {
    pub(crate) key: String,
    pub(crate) handle: acacia_loader::Handle<acacia_ui_core::UiVectorImage>,
    pub(crate) drawing: Option<std::sync::Arc<acacia_ui_core::UiVectorImage>>,
}

impl MountedNode {
    /// Record this node's damage.
    ///
    /// Anything that changes how a node resolves, lays out or draws can change
    /// what it means to a reader, so every damage recorded here stales the
    /// semantic derivation with it. The semantics pass is the only one that
    /// clears that flag, which is why it survives the style, layout and paint
    /// passes clearing their own.
    pub fn mark(&mut self, flags: DirtyFlags) {
        if flags.is_empty() {
            return;
        }
        self.dirty |= flags | DirtyFlags::SEMANTICS_DIRTY;
    }

    /// A node that has been mounted but not yet resolved, laid out or painted.
    pub(super) fn new() -> Self {
        Self {
            item_key: None,
            item_depth: None,
            item_expanded: None,
            table_sort: None,
            dirty: DirtyFlags::all(),
            pseudo_state: PseudoState::empty(),
            computed_style: ComputedStyle::default(),
            structural_matches: Default::default(),
            taffy_node: None,
            scroll_offset: [0.0, 0.0],
            scroll_extent: std::sync::OnceLock::new(),
            scrollbar_hover: None,
            scrollbar_motion: None,
            virtual_extent: None,
            container: None,
            values: Vec::new(),
            text: None,
            classes: None,
            custom_states: Vec::new(),
            presentation: Vec::new(),
            presentation_reservations: Vec::new(),
            immediate_styles: Vec::new(),
            image_source: None,
            image_placement: None,
            draw_list: None,
            vector_image: None,
            visible: true,
            selection: MountedSelection::default(),
            select: crate::systems::controls::select::SelectInteraction::default(),
            selection_style: None,
            text_ranges: Vec::new(),
        }
    }
}
