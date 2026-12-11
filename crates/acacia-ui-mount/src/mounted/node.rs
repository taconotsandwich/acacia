use acacia_core::Color;
use acacia_ui_api::{UiPropertyId, UiStateId};
use acacia_ui_layout::DirtyFlags;
use acacia_ui_paint::UiImageSource;
use acacia_ui_style::{ComputedStyle, Declaration, Overflow, OverflowAxes, PseudoState};

use super::MountedSelection;

/// One node's mounted state.
///
/// Everything here is derived or runtime state. The authored node it belongs to
/// -- tag, id, authored classes, authored attributes, inline style, topology --
/// stays in the shared document and is never written.
#[derive(Clone, Debug)]
pub struct MountedNode {
    /// Stable record identity on a projected template root.
    pub item_key: Option<super::UiSelectionKey>,
    /// The logical level of a projected tree row, rooted at zero.
    pub(crate) item_depth: Option<u32>,
    pub item_expanded: Option<bool>,
    pub(crate) table_sort: Option<bool>,
    /// What must be recomputed for this node before the next frame.
    pub dirty: DirtyFlags,
    /// Interaction state the selector engine reads for `:hover`/`:active`/
    /// `:focus`.
    pub pseudo_state: PseudoState,
    /// The style the cascade resolved for this node.
    pub computed_style: ComputedStyle,
    /// Effective `overflow` axes resolved before CSS Overflow 3 §3.3 viewport propagation.
    pub(crate) cascaded_overflow: OverflowAxes,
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
    pub virtual_extent: Option<f32>,
    /// The box a `@container` rule written under this node reads, as the last
    /// layout measured it, or `None` while this node is not a query container.
    pub container: Option<acacia_ui_style::ContainerBox>,
    /// Attribute values written at runtime, shadowing the authored ones.
    pub values: Vec<(String, String)>,
    /// Text written at runtime. On a text node it replaces that node's authored
    /// text; on an element it is the text of a writable slot the document holds
    /// no text node for.
    pub text: Option<String>,
    /// The runtime class list, or `None` while it is still the authored one.
    pub classes: Option<Vec<String>>,
    /// The custom presentation states set on this node, by the identifiers the
    /// one interned store handed out, in ascending order. A document never
    /// authors one: a state exists because a runtime surface set it.
    pub custom_states: Vec<UiStateId>,
    /// Style overrides written at runtime, in write order.
    pub presentation: Vec<Declaration>,
    /// Copy-on-write inline declarations when a style binding mutates a custom
    /// property on this node; `None` while the authored declarations still hold.
    pub(crate) inline_style: Option<Vec<Declaration>>,
    /// Lazily rebuilt `style` attribute serialization for `[style]` selectors,
    /// invalidated whenever `inline_style` mutates.
    pub(crate) style_attribute: std::sync::OnceLock<Option<String>>,
    pub(crate) immediate_styles: Vec<UiPropertyId>,
    pub(crate) presentation_reservations: Vec<(UiPropertyId, std::sync::Weak<()>)>,
    pub(crate) immediate_material_properties: Vec<ImmediateMaterialOverride>,
    pub(crate) material_property_reservations: Vec<(String, std::sync::Weak<()>)>,
    pub(crate) timeline_overrides: Vec<TimelineStyleOverride>,
    pub(crate) released_timeline_targets: Vec<acacia_ui_api::motion::UiAnimTarget>,
    /// The dynamic image source a package attached to this element, when one
    /// is attached. Paint draws it as replaced content over the background,
    /// so an element a package feeds frames to needs no CSS at all.
    pub image_source: Option<UiImageSource>,
    pub image_placement: Option<acacia_ui_paint::UiImagePlacement>,
    /// Last resolved intrinsic pixel dimensions `[width, height]` for replaced
    /// elements (`<img>`, `<video>`, `<svg>`, dynamic/element images).
    pub(crate) last_replaced_size: Option<[f32; 2]>,
    /// What a script drew into this `<canvas>` element, when it drew anything.
    pub draw_list: Option<Box<crate::presentation::DrawList>>,
    /// Synthesized SVG path data (`d`) for `<circle>`, `<line>`, and `<rect>`
    /// mounted inside an `<svg>`.
    pub(crate) svg_path: Option<String>,
    /// The vector image this `<img>`'s `src` names, while it names one.
    pub vector_image: Option<Box<VectorImageSource>>,
    /// Whether the runtime shows this node. The presentation surface's own
    /// gate: closing it forces `display: none` when styles resolve, so layout,
    /// paint, hit-testing and semantics all honour it without a second model of
    /// what is showing. Opening it removes the gate and nothing else -- a node
    /// the author hid stays hidden.
    pub visible: bool,
    /// Whether this node has resolved a style at least once (initial mount must not trigger CSS transitions).
    pub(crate) styled: bool,
    /// What this node has selected, for an element that selects.
    pub selection: MountedSelection,
    pub select: crate::systems::controls::select::SelectInteraction,
    /// What a `::selection` rule says the selected run of this node's text is
    /// drawn in, or `None` while no rule says anything about it. It is a style
    /// of a fragment rather than of a node: it has no box and no place in the
    /// tree, and it is stored here only because the fragment is part of what
    /// this node paints.
    pub selection_style: Option<SelectionStyle>,
    /// The colour resolved from `::placeholder` rules targeting this element,
    /// or `None` when no `::placeholder` rule matched it.
    pub placeholder_color: Option<Color>,
    /// The runs of a text field's value a script put a class on, by source
    /// bytes of the value they were put on, sorted and apart. An edit does not
    /// move them: the script that put them there puts them again, and until it
    /// does they are clamped to the value the field holds.
    pub text_ranges: Vec<acacia_ui_text::ClassedRange>,
    /// Internal `popover="hint"` node created for this element's `title` attribute.
    pub(crate) tooltip_node: Option<u32>,
    /// Owning element when this node is an internal `title` hint popover.
    pub(crate) tooltip_owner: Option<u32>,
}

/// How the selected run of one element's text is drawn.
///
/// Only what an author actually wrote is kept. A `background` nobody declared
/// leaves the runtime's own highlight in place, and a `color` nobody declared
/// leaves the selected glyphs the colour the rest of the text is drawn in, so
/// a rule that says one thing changes exactly that one thing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SelectionStyle {
    /// The fill drawn behind the selected run.
    pub background: Option<Color>,
    /// The colour the selected glyphs are drawn in.
    pub color: Option<Color>,
}

/// The vector image an `<img>` shows: the asset key its `src` names, the
/// handle that key loaded, and the drawing paint last filled from it.
#[derive(Clone, Debug)]
pub struct VectorImageSource {
    pub key: String,
    pub handle: acacia_loader::Handle<acacia_ui_core::UiVectorImage>,
    pub drawing: Option<std::sync::Arc<acacia_ui_core::UiVectorImage>>,
}

/// One reserved or active immediate custom material property override on a node.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ImmediateMaterialOverride {
    pub property: String,
    pub active_value: Option<acacia_value::Value>,
}

/// Active timeline property override retained above script, transition, animation, and base layers.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TimelineStyleOverride {
    pub target: acacia_ui_api::motion::UiAnimTarget,
    pub count: usize,
    pub value: Option<acacia_value::Value>,
}

impl MountedNode {
    /// Whether an active immediate driver (such as a Tween) currently holds `property`.
    pub(crate) fn holds_material_property(&self, property: &str) -> bool {
        self.immediate_material_properties
            .iter()
            .any(|entry| entry.property == property && entry.active_value.is_some())
    }

    /// Whether an active timeline override currently holds `target`.
    pub(crate) fn has_timeline_override(&self, target: &acacia_ui_api::motion::UiAnimTarget) -> bool {
        self.timeline_overrides
            .iter()
            .any(|entry| &entry.target == target && entry.count > 0)
    }

    /// Allocation-free check for an active timeline override on custom material `property`.
    pub(crate) fn has_material_timeline_override(&self, property: &str) -> bool {
        self.timeline_overrides.iter().any(|entry| {
            entry.count > 0
                && matches!(
                    &entry.target,
                    acacia_ui_api::motion::UiAnimTarget::MaterialProperty(name) if name == property
                )
        })
    }

    /// Record this node's damage.
    ///
    /// Anything that changes how a node resolves, lays out or draws can change
    /// what it means to a reader, so every damage recorded here stales the
    /// semantic derivation with it. The semantics pass is the only one that
    /// clears that flag, which is why it survives the style, layout and paint
    /// passes clearing their own.
    pub(crate) fn mark(&mut self, flags: DirtyFlags) {
        if flags.is_empty() {
            return;
        }
        self.dirty |= flags | DirtyFlags::SEMANTICS_DIRTY;
    }

    /// A node that has been mounted but not yet resolved, laid out or painted.
    pub(crate) fn new() -> Self {
        Self {
            item_key: None,
            item_depth: None,
            item_expanded: None,
            table_sort: None,
            dirty: DirtyFlags::all(),
            pseudo_state: PseudoState::empty(),
            computed_style: ComputedStyle::default(),
            cascaded_overflow: OverflowAxes {
                x: Overflow::Visible,
                y: Overflow::Visible,
            },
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
            inline_style: None,
            style_attribute: std::sync::OnceLock::new(),
            presentation_reservations: Vec::new(),
            immediate_styles: Vec::new(),
            immediate_material_properties: Vec::new(),
            material_property_reservations: Vec::new(),
            timeline_overrides: Vec::new(),
            released_timeline_targets: Vec::new(),
            image_source: None,
            image_placement: None,
            last_replaced_size: None,
            draw_list: None,
            svg_path: None,
            vector_image: None,
            visible: true,
            styled: false,
            selection: MountedSelection::default(),
            select: crate::systems::controls::select::SelectInteraction::default(),
            selection_style: None,
            placeholder_color: None,
            text_ranges: Vec::new(),
            tooltip_node: None,
            tooltip_owner: None,
        }
    }
}
