//! ECS components stored on live UI element and text entities.
//!
//! Every element and text node of a mounted UI document is an ECS entity
//! parented under its [`crate::UICanvas`] entity via [`Parent`] and
//! [`Children`]. Element entities carry [`acacia_node::NodeMarker`] and
//! [`acacia_node::NodeDimension::General`] so they interoperate with the
//! engine node model while keeping all UI metadata, style, layout, control,
//! part and text state in typed ECS components.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use acacia_core::{Color, Entity};
use acacia_ecs::{Children, Component, Parent, World};
use acacia_text::{ShapedText, TextFieldState};
use acacia_ui_api::{UICollectionId, UIStateId};
use acacia_ui_layout::DirtyFlags;
use acacia_ui_paint::UIImageSource;
use acacia_ui_style::{
    ComputedStyle, CssProperty, CustomProperties, Declaration, Overflow, OverflowAxes, PseudoElement, PseudoState,
    UIPropertyDescriptor,
};
use acacia_value::Value;
use uuid::Uuid;

use crate::canvas_state::TextMeasureKey;
use crate::mounted::{MountedSelection, UICollectionRecord, UISelectionKey};
use crate::presentation::UIBindingValue;
use crate::systems::geometry::reads;

/// Why a handle cannot be resolved against a mounted instance or cannot accept
/// a mutation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum UIHandleRefusal {
    /// The handle belongs to another canvas or to no mounted UI element.
    #[error("element handle belongs to another or unknown canvas")]
    ForeignInstance,
    /// The handle's slot was previously occupied by an entity that has been
    /// despawned or whose generation advanced.
    #[error("element handle is stale")]
    Stale,
    /// The element has element children or multiple authored text nodes and
    /// holds no single writable text slot.
    #[error("element has no single writable text slot")]
    NotWritableText,
    /// The property id does not name a writable CSS longhand.
    #[error("property is not a writable longhand")]
    NotALonghand,
    /// The supplied value is not valid for the target property or control.
    #[error("unsupported value for target property")]
    UnsupportedValue,
}

/// How the selected run of one element's text is drawn.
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
    pub handle: acacia_loader::Handle<acacia_ui_core::UIVectorImage>,
    pub drawing: Option<std::sync::Arc<acacia_ui_core::UIVectorImage>>,
}

/// Marker attached to generated child entities (`prompt_image`,
/// `default_summary`, `tooltip_node`) so cloning a live element skips them
/// instead of duplicating internal synthesized nodes.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[component(clone = skip_entity)]
pub struct UIGeneratedChild;

/// Element metadata, authored attributes and runtime overrides stored on every
/// mounted UI element entity.
#[derive(Component, Debug)]
pub struct UIElement {
    /// The canvas entity that mounted this element.
    #[entities]
    pub canvas: Entity,
    /// Lowercase HTML or engine element tag name.
    pub tag: String,
    /// Authored HTML `id` attribute, if any.
    pub id: Option<String>,
    /// Authored `acacia-id` attribute, if any.
    pub local_id: Option<String>,
    /// Authored CSS class list before runtime class writes.
    pub authored_classes: Vec<String>,
    /// Authored attribute pairs before runtime writes or removals.
    pub authored_attributes: Vec<(String, String)>,
    /// Authored inline CSS declarations before runtime overrides.
    pub authored_inline_style: Vec<Declaration>,
    /// Node UUID when this element originated from the authored `NodeAsset`
    /// document root tree or an item template rather than a synthetic node.
    pub node_id: Option<Uuid>,
    /// Whether this element is the synthetic `<menu>` picker built inside a
    /// `<select>`.
    pub is_select_picker: bool,
    /// Whether this element is an input picker popup or a node inside one.
    pub in_picker: bool,
    /// Stable record identity on a projected collection item root.
    pub item_key: Option<UISelectionKey>,
    /// Logical depth of a projected tree row, rooted at zero.
    pub item_depth: Option<u32>,
    /// Expanded state of a projected branch row in a tree view.
    pub item_expanded: Option<bool>,
    /// Active sort direction on a sortable table header cell.
    pub table_sort: Option<bool>,
    /// Attribute values written at runtime, shadowing authored ones.
    pub values: Vec<(String, String)>,
    /// Attribute names removed at runtime, hiding authored ones.
    pub removed: Vec<String>,
    /// Runtime display text on an element whose writable slot holds no text
    /// node, or on synthetic hint/summary/picker elements.
    pub text: Option<String>,
    /// Runtime class list once mutated; `None` while `authored_classes` holds.
    pub classes: Option<Vec<String>>,
    /// Custom presentation states set via `:state(...)`, sorted ascending.
    pub custom_states: Vec<UIStateId>,
    /// Copy-on-write inline declarations when bindings or engine styles mutate
    /// them; `None` while `authored_inline_style` holds.
    pub inline_style: Option<Vec<Declaration>>,
    /// Lazily rebuilt `style` attribute text for `[style]` selectors.
    pub style_attribute: OnceLock<Option<String>>,
    /// Internal `popover="hint"` entity created for this element's `title`.
    #[entities]
    pub tooltip_node: Option<Entity>,
    /// Owning element when this entity is an internal `title` hint popover.
    #[entities]
    pub tooltip_owner: Option<Entity>,
    /// Internal default `<summary>` entity owned by a `<details>` without an
    /// authored direct `<summary>`.
    #[entities]
    pub default_summary: Option<Entity>,
    /// Owning `<details>` when this entity is an internal default `<summary>`.
    #[entities]
    pub default_summary_owner: Option<Entity>,
    /// Internal `<img>` child showing an input prompt's binding glyph.
    #[entities]
    pub prompt_image: Option<Entity>,
    /// Owning `<kbd>` when this entity is a prompt's glyph `<img>`.
    #[entities]
    pub prompt_image_owner: Option<Entity>,
}

impl Clone for UIElement {
    fn clone(&self) -> Self {
        Self {
            canvas: self.canvas,
            tag: self.tag.clone(),
            id: self.id.clone(),
            local_id: self.local_id.clone(),
            authored_classes: self.authored_classes.clone(),
            authored_attributes: self.authored_attributes.clone(),
            authored_inline_style: self.authored_inline_style.clone(),
            node_id: self.node_id,
            is_select_picker: self.is_select_picker,
            in_picker: self.in_picker,
            item_key: self.item_key.clone(),
            item_depth: self.item_depth,
            item_expanded: self.item_expanded,
            table_sort: self.table_sort,
            values: self.values.clone(),
            removed: self.removed.clone(),
            text: self.text.clone(),
            classes: self.classes.clone(),
            custom_states: self.custom_states.clone(),
            inline_style: self.inline_style.clone(),
            style_attribute: OnceLock::new(),
            // Generated children carry UIGeneratedChild (skip_entity), so a
            // cloned element starts without links to the original's synthesized
            // nodes.
            tooltip_node: None,
            tooltip_owner: None,
            default_summary: None,
            default_summary_owner: None,
            prompt_image: None,
            prompt_image_owner: None,
        }
    }
}

impl UIElement {
    /// Construct a fresh element component with only its owning canvas and tag.
    pub fn new(canvas: Entity, tag: impl Into<String>) -> Self {
        Self {
            canvas,
            tag: tag.into(),
            id: None,
            local_id: None,
            authored_classes: Vec::new(),
            authored_attributes: Vec::new(),
            authored_inline_style: Vec::new(),
            node_id: None,
            is_select_picker: false,
            in_picker: false,
            item_key: None,
            item_depth: None,
            item_expanded: None,
            table_sort: None,
            values: Vec::new(),
            removed: Vec::new(),
            text: None,
            classes: None,
            custom_states: Vec::new(),
            inline_style: None,
            style_attribute: OnceLock::new(),
            tooltip_node: None,
            tooltip_owner: None,
            default_summary: None,
            default_summary_owner: None,
            prompt_image: None,
            prompt_image_owner: None,
        }
    }

    /// Authored attribute lookup (case-insensitive on ASCII names, matching
    /// `DomNode::attribute`).
    pub fn authored_attribute(&self, name: &str) -> Option<&str> {
        self.authored_attributes
            .iter()
            .find(|(attr, _)| attr.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    /// Active class list (runtime override if set, otherwise authored).
    pub fn classes(&self) -> &[String] {
        self.classes.as_deref().unwrap_or(&self.authored_classes)
    }

    /// Active inline CSS declarations (runtime override if set, otherwise
    /// authored).
    pub fn inline_declarations(&self) -> &[Declaration] {
        self.inline_style.as_deref().unwrap_or(&self.authored_inline_style)
    }

    /// Whether `state` is set on this element.
    pub fn has_custom_state(&self, state: UIStateId) -> bool {
        self.custom_states.binary_search(&state).is_ok()
    }

    /// Effective `style` attribute text, lazily formatted from active inline
    /// declarations.
    pub fn style_attribute(&self) -> Option<&str> {
        self.style_attribute
            .get_or_init(|| {
                let decls = self.inline_declarations();
                if decls.is_empty() {
                    return self.authored_attribute("style").map(str::to_owned);
                }
                Some(crate::ecs_dom::format_inline_style(decls))
            })
            .as_deref()
    }

    /// Explicit attribute value on this element: runtime override, removed
    /// tombstone, lazily formatted `style`, or authored attribute.
    pub fn own_attribute(&self, name: &str) -> Option<&str> {
        if let Some(value) = self
            .values
            .iter()
            .find(|(value_name, _)| value_name == name)
            .map(|(_, value)| value.as_str())
        {
            return Some(value);
        }
        if self.removed.iter().any(|removed| removed == name) {
            return None;
        }
        if name.eq_ignore_ascii_case("style") {
            return self.style_attribute();
        }
        self.authored_attribute(name)
    }

    /// Authored identifier used in events and inspection: `acacia-id` first,
    /// then HTML `id`.
    pub fn authored_id(&self) -> Option<&str> {
        self.local_id.as_deref().or(self.id.as_deref())
    }
}

/// Text run stored on a mounted UI text node entity.
#[derive(Component, Clone, Debug)]
pub struct UIText {
    /// The canvas entity that mounted this text node.
    #[entities]
    pub canvas: Entity,
    /// Authored text from the compiled document.
    pub authored: String,
    /// Runtime text replacement, when written via a text slot or binding.
    pub runtime: Option<String>,
    /// Node UUID when originated from the authored `NodeAsset` document.
    pub node_id: Option<Uuid>,
}

impl UIText {
    pub fn new(canvas: Entity, authored: impl Into<String>, node_id: Option<Uuid>) -> Self {
        Self {
            canvas,
            authored: authored.into(),
            runtime: None,
            node_id,
        }
    }

    /// Current displayed text of this text node.
    pub fn text(&self) -> &str {
        self.runtime.as_deref().unwrap_or(&self.authored)
    }
}

/// Resolved CSS style and fragment styles stored on every UI element and text
/// entity.
///
/// The computed style is written only through the methods here: each says
/// to the canvas when it changes a longhand the stacking plan reads. The
/// canvas also counts the entities whose opacity the compositor carries.
#[derive(Component, Debug)]
#[component(clone = skip)]
pub struct UIComputedStyle {
    computed: ComputedStyle,
    marks: Arc<UIMarkCounts>,
    /// Effective `overflow` axes resolved before CSS Overflow 3 §3.3 viewport
    /// propagation.
    pub cascaded_overflow: OverflowAxes,
    pub structural_matches: acacia_ui_style::StructuralMatches,
    /// Whether this entity has resolved a style at least once (initial mount
    /// does not trigger CSS transitions).
    pub styled: bool,
    /// Resolved `::selection` fragment highlight style, if authored.
    pub selection_style: Option<SelectionStyle>,
    /// Resolved `::placeholder` colour, if authored.
    pub placeholder_color: Option<Color>,
    /// Compositor-promoted opacity override driven by active motion.
    compositor_opacity: Option<f32>,
}

impl UIComputedStyle {
    /// The style of an entity new to the canvas `marks` counts for.
    pub fn new(marks: Arc<UIMarkCounts>) -> Self {
        Self {
            computed: ComputedStyle::default(),
            marks,
            cascaded_overflow: OverflowAxes {
                x: Overflow::Visible,
                y: Overflow::Visible,
            },
            structural_matches: Default::default(),
            styled: false,
            selection_style: None,
            placeholder_color: None,
            compositor_opacity: None,
        }
    }

    /// The opacity the compositor carries for this entity while motion drives
    /// it, written there without a mark on the entity.
    pub fn compositor_opacity(&self) -> Option<f32> {
        self.compositor_opacity
    }

    /// Hand the opacity of this entity to the compositor, or take it back
    /// with `None`.
    pub fn set_compositor_opacity(&mut self, opacity: Option<f32>) {
        self.marks
            .composited_moved(self.compositor_opacity.is_some(), opacity.is_some());
        self.compositor_opacity = opacity;
    }

    /// The computed style of this entity.
    pub fn computed(&self) -> &ComputedStyle {
        &self.computed
    }

    /// Replace the computed style.
    pub fn set_computed(&mut self, style: ComputedStyle) {
        if reads::differ(&self.computed, &style) {
            self.marks.restacked();
        }
        self.computed = style;
    }

    /// Apply one declaration of the longhand `row` describes.
    pub fn apply_longhand(&mut self, row: &UIPropertyDescriptor, declaration: &CssProperty) {
        if reads::reads(row) {
            self.marks.restacked();
        }
        row.apply(&mut self.computed, declaration);
    }

    /// Write a sampled keyframe value of the longhand `row` describes.
    pub fn set_keyframe_value(&mut self, row: &UIPropertyDescriptor, value: &Value) {
        if reads::reads(row) {
            self.marks.restacked();
        }
        row.set_keyframe_value(&mut self.computed, value);
    }

    /// Replace the used `overflow` of both axes.
    pub fn set_overflow(&mut self, overflow: OverflowAxes) {
        if self.computed.overflow() != overflow {
            self.marks.restacked();
        }
        self.computed.overflow_x = overflow.x;
        self.computed.overflow_y = overflow.y;
    }

    /// Replace the custom properties this entity resolves `var()` against.
    pub fn set_custom_properties(&mut self, properties: Arc<CustomProperties>) {
        self.computed.custom_properties = properties;
    }

    /// Replace the root font size and line height `rem` and `rlh` resolve
    /// against.
    pub fn set_root_font(&mut self, size: f32, line_height: f32) {
        self.computed.root_font_size = size;
        self.computed.root_line_height = line_height;
    }

    /// Set the material property `name`, or take it off with `None`.
    pub fn set_material_property(&mut self, name: &str, value: Option<Value>) {
        match value {
            Some(value) => {
                self.computed.material_properties.insert_in_place(name, value);
            }
            None => {
                self.computed.material_properties.remove(name);
            }
        }
    }
}

impl Clone for UIComputedStyle {
    /// A copy carries the compositor opacity of the original, and is counted
    /// for it.
    fn clone(&self) -> Self {
        self.marks.composited_moved(false, self.compositor_opacity.is_some());
        Self {
            computed: self.computed.clone(),
            marks: Arc::clone(&self.marks),
            cascaded_overflow: self.cascaded_overflow,
            structural_matches: self.structural_matches.clone(),
            styled: self.styled,
            selection_style: self.selection_style,
            placeholder_color: self.placeholder_color,
            compositor_opacity: self.compositor_opacity,
        }
    }
}

impl Drop for UIComputedStyle {
    fn drop(&mut self) {
        self.marks.composited_moved(self.compositor_opacity.is_some(), false);
    }
}

#[derive(Clone, Debug, PartialEq)]
struct UIPartEntry {
    rest: Option<ComputedStyle>,
    active: Option<(PseudoState, ComputedStyle)>,
}

/// Resolved styles and interaction states for an element's pseudo-element
/// parts that carry no layout node of their own (`::backdrop`, `::marker`,
/// `::checkmark`, etc.).
#[derive(Component, Clone, Debug, Default)]
#[component(clone = skip)]
pub struct UIPartStyles {
    states: Vec<(PseudoElement, PseudoState)>,
    styles: Vec<(PseudoElement, UIPartEntry)>,
}

impl UIPartStyles {
    /// Current interaction state of `slot` on this element.
    pub fn state(&self, slot: PseudoElement) -> PseudoState {
        self.states
            .iter()
            .find(|(part, _)| *part == slot)
            .map_or_else(PseudoState::empty, |(_, state)| *state)
    }

    /// Whether this element holds a non-empty interaction state for `slot`.
    pub fn has_state(&self, slot: PseudoElement) -> bool {
        self.states.iter().any(|(part, _)| *part == slot)
    }

    /// Update the interaction state of `slot`, returning `true` when it
    /// changed.
    pub fn set_state(&mut self, slot: PseudoElement, state: PseudoState) -> bool {
        let current = self.state(slot);
        if current == state {
            return false;
        }
        if state.is_empty() {
            self.states.retain(|(part, _)| *part != slot);
        } else if let Some((_, entry)) = self.states.iter_mut().find(|(part, _)| *part == slot) {
            *entry = state;
        } else {
            self.states.push((slot, state));
        }
        true
    }

    /// Resolved style for `slot` in its current part state.
    pub fn get(&self, slot: PseudoElement) -> Option<&ComputedStyle> {
        self.get_in_state(slot, self.state(slot))
    }

    /// Resolved style for `slot` in `state`, falling back to the resting style.
    pub fn get_in_state(&self, slot: PseudoElement, state: PseudoState) -> Option<&ComputedStyle> {
        let entry = self.styles.iter().find(|(part, _)| *part == slot).map(|(_, e)| e)?;
        if !state.is_empty()
            && let Some((active_state, style)) = &entry.active
            && *active_state == state
        {
            return Some(style);
        }
        entry.rest.as_ref()
    }

    /// Store resolved resting and state-specific styles for `slot`, returning
    /// `true` when the stored styles changed.
    pub fn reconcile(
        &mut self,
        slot: PseudoElement,
        rest: Option<ComputedStyle>,
        active: Option<(PseudoState, ComputedStyle)>,
    ) -> bool {
        let next = if rest.is_none() && active.is_none() {
            None
        } else {
            Some(UIPartEntry { rest, active })
        };
        let existing = self.styles.iter().position(|(part, _)| *part == slot);
        if existing.map(|i| &self.styles[i].1) == next.as_ref() {
            return false;
        }
        match (existing, next) {
            (Some(i), Some(entry)) => self.styles[i].1 = entry,
            (None, Some(entry)) => self.styles.push((slot, entry)),
            (Some(i), None) => {
                self.styles.swap_remove(i);
            }
            (None, None) => {}
        }
        true
    }

    /// Drop every part state and style on this element.
    pub fn clear(&mut self) {
        self.states.clear();
        self.styles.clear();
    }
}

/// How many element and text entities of one canvas carry each mark.
///
/// Every [`UILayoutState`] of a canvas holds the counts of that canvas and
/// moves them with each change of its own marks, so the canvas knows that no
/// entity of it carries a mark without visiting one.
///
/// The canvas also counts here how often something its boxes stack by
/// changed: a longhand the stacking plan reads, a scroll offset, an entity
/// that came, went or was copied, a derived box, an attribute, and a layout
/// mark set or taken, since the layout pass between the two moves boxes. And
/// it counts the entities whose opacity the compositor carries, which moves
/// without a mark.
#[derive(Debug, Default)]
pub struct UIMarkCounts {
    marked: [AtomicU32; 4],
    restacks: AtomicU64,
    composited: AtomicU32,
}

impl UIMarkCounts {
    /// Whether any entity carries one of `flags`.
    pub fn any(&self, flags: DirtyFlags) -> bool {
        Self::each(flags).any(|kind| self.marked[kind].load(Ordering::Relaxed) != 0)
    }

    /// The index of each single mark in `flags`.
    fn each(flags: DirtyFlags) -> impl Iterator<Item = usize> {
        (0..4).filter(move |kind| flags.bits() & (1 << kind) != 0)
    }

    fn moved(&self, from: DirtyFlags, to: DirtyFlags) {
        for kind in Self::each(to - from) {
            self.marked[kind].fetch_add(1, Ordering::Relaxed);
        }
        for kind in Self::each(from - to) {
            self.marked[kind].fetch_sub(1, Ordering::Relaxed);
        }
        if (from ^ to).contains(DirtyFlags::LAYOUT_DIRTY) {
            self.restacked();
        }
    }

    /// How often something the boxes of the canvas stack by has changed.
    pub(crate) fn restacks(&self) -> u64 {
        self.restacks.load(Ordering::Relaxed)
    }

    /// Whether the compositor carries the opacity of any entity.
    pub(crate) fn composited(&self) -> bool {
        self.composited.load(Ordering::Relaxed) != 0
    }

    fn composited_moved(&self, from: bool, to: bool) {
        if to && !from {
            self.composited.fetch_add(1, Ordering::Relaxed);
        } else if from && !to {
            self.composited.fetch_sub(1, Ordering::Relaxed);
        }
    }

    /// Count a change to something the boxes of the canvas stack by.
    pub(crate) fn restacked(&self) {
        self.restacks.fetch_add(1, Ordering::Relaxed);
    }
}

/// Dirty flags, layout tree link, scroll state, container query metrics and
/// replaced visual content stored on every UI element and text entity.
#[derive(Component, Debug)]
#[component(clone = skip)]
pub struct UILayoutState {
    dirty: DirtyFlags,
    marks: Arc<UIMarkCounts>,
    pub taffy_node: Option<taffy::NodeId>,
    scroll_offset: [f32; 2],
    pub scroll_extent: OnceLock<[f32; 2]>,
    pub scrollbar_hover: Option<crate::systems::scroll::bar::BarHover>,
    pub virtual_extent: Option<f32>,
    pub container: Option<acacia_ui_style::ContainerBox>,
    pub image_source: Option<UIImageSource>,
    pub image_placement: Option<acacia_ui_paint::UIImagePlacement>,
    pub last_replaced_size: Option<[f32; 2]>,
    pub last_control_size: Option<[f32; 2]>,
    pub draw_list: Option<Box<crate::presentation::DrawList>>,
    pub svg_path: Option<String>,
    pub vector_image: Option<Box<VectorImageSource>>,
}

impl UILayoutState {
    /// The state of an entity new to the canvas `marks` counts for: every
    /// pass has yet to see it.
    pub fn new(marks: Arc<UIMarkCounts>) -> Self {
        marks.moved(DirtyFlags::empty(), DirtyFlags::all());
        Self {
            dirty: DirtyFlags::all(),
            marks,
            taffy_node: None,
            scroll_offset: [0.0, 0.0],
            scroll_extent: OnceLock::new(),
            scrollbar_hover: None,
            virtual_extent: None,
            container: None,
            image_source: None,
            image_placement: None,
            last_replaced_size: None,
            last_control_size: None,
            draw_list: None,
            svg_path: None,
            vector_image: None,
        }
    }

    /// Record damage on this entity, staling semantic derivation alongside any
    /// non-empty flag set.
    pub fn mark(&mut self, flags: DirtyFlags) {
        if flags.is_empty() {
            return;
        }
        self.mark_exactly(flags | DirtyFlags::SEMANTICS_DIRTY);
    }

    /// The marks this entity carries.
    pub fn dirty(&self) -> DirtyFlags {
        self.dirty
    }

    /// Add `flags` and nothing else, for damage that leaves what the entity
    /// means as it was, or that is the semantic mark itself.
    pub fn mark_exactly(&mut self, flags: DirtyFlags) {
        let marked = self.dirty | flags;
        self.marks.moved(self.dirty, marked);
        self.dirty = marked;
    }

    /// How far the content of this entity is scrolled.
    pub fn scroll_offset(&self) -> [f32; 2] {
        self.scroll_offset
    }

    /// Scroll the content of this entity to `offset`.
    pub fn set_scroll_offset(&mut self, offset: [f32; 2]) {
        if self.scroll_offset != offset {
            self.marks.restacked();
        }
        self.scroll_offset = offset;
    }

    /// Take `flags` off, for the pass that has seen the entity.
    pub fn clear(&mut self, flags: DirtyFlags) {
        let left = self.dirty - flags;
        self.marks.moved(self.dirty, left);
        self.dirty = left;
    }
}

impl Clone for UILayoutState {
    /// A copy carries the marks of the original, and is counted for them.
    fn clone(&self) -> Self {
        self.marks.moved(DirtyFlags::empty(), self.dirty);
        self.marks.restacked();
        Self {
            dirty: self.dirty,
            marks: Arc::clone(&self.marks),
            taffy_node: self.taffy_node,
            scroll_offset: self.scroll_offset,
            scroll_extent: self.scroll_extent.clone(),
            scrollbar_hover: self.scrollbar_hover,
            virtual_extent: self.virtual_extent,
            container: self.container,
            image_source: self.image_source.clone(),
            image_placement: self.image_placement,
            last_replaced_size: self.last_replaced_size,
            last_control_size: self.last_control_size,
            draw_list: self.draw_list.clone(),
            svg_path: self.svg_path.clone(),
            vector_image: self.vector_image.clone(),
        }
    }
}

impl Drop for UILayoutState {
    fn drop(&mut self) {
        self.marks.moved(self.dirty, DirtyFlags::empty());
        self.marks.restacked();
    }
}

/// Interaction, selection and native form control state stored on UI element
/// entities.
#[derive(Component, Clone, Debug)]
#[component(clone = skip)]
pub struct UIControlState {
    pub pseudo_state: PseudoState,
    pub selection: MountedSelection,
    pub select: crate::systems::controls::select::SelectInteraction,
    pub text_field: Option<TextFieldState>,
    pub text_ranges: Vec<acacia_text::ClassedRange>,
    pub date_field: Option<Box<crate::systems::controls::date_field::DateField>>,
    pub file_selection: Option<Box<crate::systems::controls::file::FileSelection>>,
}

impl Default for UIControlState {
    fn default() -> Self {
        Self {
            pseudo_state: PseudoState::empty(),
            selection: MountedSelection::default(),
            select: Default::default(),
            text_field: None,
            text_ranges: Vec::new(),
            date_field: None,
            file_selection: None,
        }
    }
}

/// Final shaped text and atlas placement keys stored on UI text and element
/// entities.
#[derive(Component, Clone, Debug, Default)]
#[component(clone = skip)]
pub struct UITextState {
    pub shaped: Option<ShapedText>,
    pub measure_key: Option<TextMeasureKey>,
    pub atlas_key: Option<TextMeasureKey>,
}

/// Document binding slot inputs stored on a mounted [`crate::UICanvas`]
/// entity.
///
/// Direct ECS mutations trigger [`ui_binding_sync_system`](crate::systems::ui_binding_sync_system)
/// through `Changed<UICanvasBindings>`, driving bound elements via the element
/// write API.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct UICanvasBindings {
    /// Current binding slot values indexed by the document's binding slot table.
    pub values: Vec<Option<UIBindingValue>>,
}

impl UICanvasBindings {
    pub fn new(slot_count: usize) -> Self {
        Self {
            values: vec![None; slot_count],
        }
    }
}

/// Collection record inputs stored on a mounted [`crate::UICanvas`] entity.
///
/// Direct ECS mutations trigger [`ui_binding_sync_system`](crate::systems::ui_binding_sync_system)
/// through `Changed<UICanvasCollections>`, validating and projecting updated
/// collections through the item template clone and element write APIs.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct UICanvasCollections {
    /// Current records per declared collection, in document order.
    pub entries: Vec<(UICollectionId, Vec<UICollectionRecord>)>,
}

impl UICanvasCollections {
    pub fn new(collections: impl IntoIterator<Item = UICollectionId>) -> Self {
        Self {
            entries: collections.into_iter().map(|id| (id, Vec::new())).collect(),
        }
    }

    pub fn records(&self, collection: UICollectionId) -> Option<&[UICollectionRecord]> {
        self.entries
            .iter()
            .find(|(id, _)| *id == collection)
            .map(|(_, records)| records.as_slice())
    }

    pub fn set_records(&mut self, collection: UICollectionId, records: Vec<UICollectionRecord>) -> bool {
        let Some((_, slot)) = self.entries.iter_mut().find(|(id, _)| *id == collection) else {
            return false;
        };
        if *slot == records {
            return false;
        }
        *slot = records;
        true
    }
}

/// Register every ECS component used by mounted UI element and text entities,
/// and install entity-despawn cleanup for [`acacia_events::EventListeners`].
pub fn register_ui_element_components(world: &mut World) {
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    world.register_component::<acacia_node::NodeMarker>("NodeMarker");
    world.register_component::<acacia_node::NodeDimension>("NodeDimension");
    acacia_node::NodeInstanceSource::register(world);
    world.register_component::<UIElement>("UIElement");
    world.register_component::<UIText>("UIText");
    world.register_component::<UIGeneratedChild>("UIGeneratedChild");
    world.register_component::<UIComputedStyle>("UIComputedStyle");
    world.register_component::<UIPartStyles>("UIPartStyles");
    world.register_component::<UILayoutState>("UILayoutState");
    world.register_component::<UIControlState>("UIControlState");
    world.register_component::<UITextState>("UITextState");
    world.register_component::<UICanvasBindings>("UICanvasBindings");
    world.register_component::<UICanvasCollections>("UICanvasCollections");
    acacia_events::install_entity_listener_cleanup(world);
}

/// Spawn one detached prototype UI element entity (no derived runtime state).
pub(crate) fn spawn_ui_element_prototype(world: &mut World, element: UIElement) -> Entity {
    let entity = world.spawn();
    world.insert_bundle(
        entity,
        (acacia_node::NodeMarker, acacia_node::NodeDimension::General, element),
    );
    entity
}

/// Spawn one detached prototype UI text entity (no derived runtime state).
pub(crate) fn spawn_ui_text_prototype(world: &mut World, text: UIText) -> Entity {
    let entity = world.spawn();
    world.insert(entity, text);
    entity
}

/// Attach fresh default runtime state components onto cloned UI element and
/// text entities so a clone never shares live `taffy::NodeId` or cached state.
pub(crate) fn attach_ui_runtime_components(world: &mut World, entities: &[Entity], marks: &Arc<UIMarkCounts>) {
    for &entity in entities {
        if world.get::<UIElement>(entity).is_some() {
            world.insert_bundle(
                entity,
                (
                    UIComputedStyle::new(Arc::clone(marks)),
                    UIPartStyles::default(),
                    UILayoutState::new(Arc::clone(marks)),
                    UIControlState::default(),
                    UITextState::default(),
                ),
            );
        } else if world.get::<UIText>(entity).is_some() {
            world.insert_bundle(
                entity,
                (
                    UIComputedStyle::new(Arc::clone(marks)),
                    UILayoutState::new(Arc::clone(marks)),
                    UITextState::default(),
                ),
            );
        }
    }
}

/// Spawn one UI element entity with its full component bundle in a single
/// archetype transition.
pub(crate) fn spawn_ui_element(world: &mut World, element: UIElement, marks: &Arc<UIMarkCounts>) -> Entity {
    let entity = world.spawn();
    world.insert_bundle(
        entity,
        (
            acacia_node::NodeMarker,
            acacia_node::NodeDimension::General,
            element,
            UIComputedStyle::new(Arc::clone(marks)),
            UIPartStyles::default(),
            UILayoutState::new(Arc::clone(marks)),
            UIControlState::default(),
            UITextState::default(),
        ),
    );
    entity
}

/// Spawn one UI text node entity with its component bundle in a single
/// archetype transition.
pub(crate) fn spawn_ui_text(world: &mut World, text: UIText, marks: &Arc<UIMarkCounts>) -> Entity {
    let entity = world.spawn();
    world.insert_bundle(
        entity,
        (
            text,
            UIComputedStyle::new(Arc::clone(marks)),
            UILayoutState::new(Arc::clone(marks)),
            UITextState::default(),
        ),
    );
    entity
}
