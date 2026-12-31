//! Borrowed read views over a mounted UI canvas backed by ECS components and
//! [`Parent`]/[`Children`] hierarchy links.

mod dom_access;
mod values;

pub(crate) use values::format_inline_style;

use acacia_core::Entity;
use acacia_ecs::{Children, ComponentRef, ComponentView, Parent, World};
use acacia_text::{ShapedText, TextFieldState};
use acacia_ui_layout::{DirtyFlags, VisualOrder};
use acacia_ui_style::{ComputedStyle, PseudoElement, PseudoState};

use crate::canvas_state::TextMeasureKey;
use crate::components::{UIComputedStyle, UIControlState, UIElement, UILayoutState, UIPartStyles, UIText, UITextState};
use crate::mounted::{MountedUIInstance, UISelectionKey, character_width_in, line_height_in, on_device_pixels};
use crate::popup::UIPopupLayer;
use crate::systems::controls::date_field::DateField;
use crate::systems::controls::file::FileSelection;

/// Shared ECS component views borrowed once from a [`World`] for read-only UI
/// passes (style reads, hit testing, semantics, paint, inspection).
pub struct UIWorldViews<'w> {
    pub world: &'w World,
    pub elements: ComponentView<'w, UIElement>,
    pub texts: ComponentView<'w, UIText>,
    pub styles: ComponentView<'w, UIComputedStyle>,
    pub parts: ComponentView<'w, UIPartStyles>,
    pub layouts: ComponentView<'w, UILayoutState>,
    pub controls: ComponentView<'w, UIControlState>,
    pub text_states: ComponentView<'w, UITextState>,
    pub parents: ComponentView<'w, Parent>,
    pub children: ComponentView<'w, Children>,
}

impl<'w> UIWorldViews<'w> {
    /// Borrow read-only views over all UI entity components in `world`.
    ///
    /// Each view walks every archetype of the world, so a pass over many nodes
    /// opens the views once for all of them.
    pub fn new(world: &'w World) -> Self {
        #[cfg(any(test, feature = "test-support"))]
        crate::test_support::VIEW_BUILDS.with(|builds| builds.set(builds.get() + 1));
        Self {
            world,
            elements: world.component_view::<UIElement>(),
            texts: world.component_view::<UIText>(),
            styles: world.component_view::<UIComputedStyle>(),
            parts: world.component_view::<UIPartStyles>(),
            layouts: world.component_view::<UILayoutState>(),
            controls: world.component_view::<UIControlState>(),
            text_states: world.component_view::<UITextState>(),
            parents: world.component_view::<Parent>(),
            children: world.component_view::<Children>(),
        }
    }

    /// Create a copyable [`UITreeView`] for `instance`.
    pub fn tree<'a>(&'a self, instance: &'a MountedUIInstance) -> UITreeView<'a, 'w> {
        self.tree_parts(
            instance.root(),
            &instance.visual_order,
            &instance.popups,
            &instance.font_metrics,
            instance.device_ratio,
        )
    }

    /// Create a copyable [`UITreeView`] from disjoint instance fields so callers
    /// can mutably borrow other fields (such as `layout_tree` or `inline_layout`)
    /// at the same time.
    pub fn tree_parts<'a>(
        &'a self,
        root: Entity,
        visual_order: &'a VisualOrder,
        popups: &'a UIPopupLayer,
        fonts: &'a acacia_text::FontMetricsSource,
        device_ratio: f32,
    ) -> UITreeView<'a, 'w> {
        UITreeView {
            world: self.world,
            root,
            elements: self.elements.as_ref(),
            texts: self.texts.as_ref(),
            styles: self.styles.as_ref(),
            parts: self.parts.as_ref(),
            layouts: self.layouts.as_ref(),
            controls: self.controls.as_ref(),
            text_states: self.text_states.as_ref(),
            parents: self.parents.as_ref(),
            children: self.children.as_ref(),
            visual_order,
            popups,
            fonts,
            device_ratio,
        }
    }
}

/// Copyable read view of one mounted UI canvas over ECS components and
/// [`Parent`]/[`Children`].
#[derive(Clone, Copy)]
pub struct UITreeView<'a, 'w> {
    pub world: &'w World,
    pub root: Entity,
    pub elements: ComponentRef<'a, 'w, UIElement>,
    pub texts: ComponentRef<'a, 'w, UIText>,
    pub styles: ComponentRef<'a, 'w, UIComputedStyle>,
    pub parts: ComponentRef<'a, 'w, UIPartStyles>,
    pub layouts: ComponentRef<'a, 'w, UILayoutState>,
    pub controls: ComponentRef<'a, 'w, UIControlState>,
    pub text_states: ComponentRef<'a, 'w, UITextState>,
    pub parents: ComponentRef<'a, 'w, Parent>,
    pub children: ComponentRef<'a, 'w, Children>,
    /// The order each box's children are laid out, painted and hit-tested in.
    pub visual_order: &'a VisualOrder,
    /// Open popups projected by this canvas.
    pub popups: &'a UIPopupLayer,
    /// Font metrics used for `ch`, `ex` and `normal` line-height.
    pub(crate) fonts: &'a acacia_text::FontMetricsSource,
    /// Device pixels per layout pixel on the canvas's window.
    pub(crate) device_ratio: f32,
}

impl<'a, 'w> UITreeView<'a, 'w> {
    /// Root element entity of this mounted document.
    #[inline]
    pub fn root(self) -> Entity {
        self.root
    }

    /// Whether `entity` is a live UI element or text entity.
    #[inline]
    pub fn is_live(self, entity: Entity) -> bool {
        self.elements.get(entity).is_some() || self.texts.get(entity).is_some()
    }

    /// Whether `entity` is a UI element entity.
    #[inline]
    pub fn is_element(self, entity: Entity) -> bool {
        self.elements.get(entity).is_some()
    }

    /// Whether `entity` is a UI text node entity.
    #[inline]
    pub fn is_text(self, entity: Entity) -> bool {
        self.texts.get(entity).is_some()
    }

    #[inline]
    pub fn element(self, entity: Entity) -> Option<&'a UIElement> {
        self.elements.get(entity)
    }

    #[inline]
    pub fn text_component(self, entity: Entity) -> Option<&'a UIText> {
        self.texts.get(entity)
    }

    #[inline]
    pub fn style_component(self, entity: Entity) -> Option<&'a UIComputedStyle> {
        self.styles.get(entity)
    }

    #[inline]
    pub fn layout_component(self, entity: Entity) -> Option<&'a UILayoutState> {
        self.layouts.get(entity)
    }

    #[inline]
    pub fn control_component(self, entity: Entity) -> Option<&'a UIControlState> {
        self.controls.get(entity)
    }

    #[inline]
    pub fn text_state(self, entity: Entity) -> Option<&'a UITextState> {
        self.text_states.get(entity)
    }

    #[inline]
    pub fn parts_component(self, entity: Entity) -> Option<&'a UIPartStyles> {
        self.parts.get(entity)
    }

    /// Resolved style for pseudo-element part `(owner, slot)` in its active state.
    #[inline]
    pub fn part_style(self, owner: Entity, slot: PseudoElement) -> Option<&'a ComputedStyle> {
        self.parts.get(owner).and_then(|parts| parts.get(slot))
    }

    /// Active interaction state for pseudo-element part `(owner, slot)`.
    #[inline]
    pub fn part_state(self, owner: Entity, slot: PseudoElement) -> PseudoState {
        self.parts
            .get(owner)
            .map_or_else(PseudoState::empty, |parts| parts.state(slot))
    }

    /// Every entity in this canvas holding a non-empty interaction state for `slot`.
    pub fn part_owners_with_state(self, slot: PseudoElement) -> Vec<Entity> {
        self.pre_order()
            .filter(|&entity| self.parts.get(entity).is_some_and(|parts| parts.has_state(slot)))
            .collect()
    }

    /// Element tag name, or `""` for text nodes.
    #[inline]
    pub fn tag(self, entity: Entity) -> &'a str {
        self.elements.get(entity).map_or("", |el| el.tag.as_str())
    }

    /// Authored HTML `id` attribute, if any.
    #[inline]
    pub fn id(self, entity: Entity) -> Option<&'a str> {
        self.elements.get(entity).and_then(|el| el.id.as_deref())
    }

    /// Authored `acacia-id` attribute, if any.
    #[inline]
    pub fn local_id(self, entity: Entity) -> Option<&'a str> {
        self.elements.get(entity).and_then(|el| el.local_id.as_deref())
    }

    /// Authored identifier (`acacia-id` falling back to HTML `id`).
    #[inline]
    pub fn authored_id(self, entity: Entity) -> Option<&'a str> {
        self.elements.get(entity).and_then(UIElement::authored_id)
    }

    /// Resolved computed style of `entity`.
    #[inline]
    pub fn style(self, entity: Entity) -> &'a ComputedStyle {
        &self
            .styles
            .get(entity)
            .expect("live UI entity carries UIComputedStyle")
            .computed
    }

    /// Resolved computed style if `entity` is live.
    #[inline]
    pub fn try_style(self, entity: Entity) -> Option<&'a ComputedStyle> {
        self.styles.get(entity).map(|s| &s.computed)
    }

    #[inline]
    pub fn taffy_node(self, entity: Entity) -> Option<taffy::NodeId> {
        self.layouts.get(entity).and_then(|l| l.taffy_node)
    }

    #[inline]
    pub fn dirty(self, entity: Entity) -> DirtyFlags {
        self.layouts.get(entity).map_or(DirtyFlags::empty(), |l| l.dirty())
    }

    #[inline]
    pub fn scroll_offset(self, entity: Entity) -> [f32; 2] {
        self.layouts.get(entity).map_or([0.0, 0.0], |l| l.scroll_offset)
    }

    #[inline]
    pub fn virtual_extent(self, entity: Entity) -> Option<f32> {
        self.layouts.get(entity).and_then(|l| l.virtual_extent)
    }

    #[inline]
    pub fn container(self, entity: Entity) -> Option<acacia_ui_style::ContainerBox> {
        self.layouts.get(entity).and_then(|l| l.container)
    }

    #[inline]
    pub fn pseudo_state(self, entity: Entity) -> PseudoState {
        self.controls
            .get(entity)
            .map_or_else(PseudoState::empty, |c| c.pseudo_state)
    }

    /// Editable field state of `entity`, if any.
    #[inline]
    pub fn field(self, entity: Entity) -> Option<&'a TextFieldState> {
        self.controls.get(entity).and_then(|c| c.text_field.as_ref())
    }

    /// Active IME preedit text on `entity`, or `""`.
    #[inline]
    pub fn preedit(self, entity: Entity) -> &'a str {
        self.field(entity).map_or("", TextFieldState::preedit)
    }

    #[inline]
    pub fn shaped_text(self, entity: Entity) -> Option<&'a ShapedText> {
        self.text_states.get(entity).and_then(|t| t.shaped.as_ref())
    }

    #[inline]
    pub fn shaped_text_key(self, entity: Entity) -> Option<&'a TextMeasureKey> {
        self.text_states.get(entity).and_then(|t| t.measure_key.as_ref())
    }

    #[inline]
    pub fn compositor_opacity(self, entity: Entity) -> Option<f32> {
        self.styles.get(entity).and_then(|s| s.compositor_opacity)
    }

    /// Parent UI element entity within this document, stopping at [`Self::root`].
    #[inline]
    pub fn parent(self, entity: Entity) -> Option<Entity> {
        if entity == self.root {
            return None;
        }
        self.parents
            .get(entity)
            .map(|p| p.0)
            .filter(|&parent| self.elements.get(parent).is_some())
    }

    /// Direct children in DOM order.
    #[inline]
    pub fn children(self, entity: Entity) -> &'a [Entity] {
        self.children.get(entity).map_or(&[], |c| c.0.as_slice())
    }

    /// Direct children in visual layout/paint/hit-test order.
    #[inline]
    pub fn visual_children(self, entity: Entity) -> &'a [Entity] {
        self.visual_order.children(entity, self.children(entity))
    }

    /// Direct element children in DOM order.
    pub fn element_children(self, parent: Entity) -> impl Iterator<Item = Entity> + 'a {
        self.children(parent)
            .iter()
            .copied()
            .filter(move |&child| self.elements.get(child).is_some())
    }

    /// Direct text-node children in DOM order.
    pub fn direct_text_nodes(self, parent: Entity) -> impl Iterator<Item = Entity> + 'a {
        self.children(parent)
            .iter()
            .copied()
            .filter(move |&child| self.texts.get(child).is_some())
    }

    /// Walk every UI element and text entity in this document in pre-order DFS
    /// starting at [`Self::root`]. Parents always precede their children.
    pub fn pre_order(self) -> PreOrderIter<'a, 'w> {
        let mut stack = Vec::with_capacity(32);
        if self.is_live(self.root) {
            stack.push(self.root);
        }
        PreOrderIter {
            children: self.children,
            stack,
        }
    }

    /// Walk every UI entity in the subtree rooted at `start` in pre-order DFS.
    pub fn subtree_pre_order(self, start: Entity) -> PreOrderIter<'a, 'w> {
        let mut stack = Vec::with_capacity(16);
        if self.is_live(start) {
            stack.push(start);
        }
        PreOrderIter {
            children: self.children,
            stack,
        }
    }

    #[inline]
    pub fn is_picker_node(self, entity: Entity) -> bool {
        self.elements.get(entity).is_some_and(|el| el.in_picker)
    }

    #[inline]
    pub fn is_select_picker(self, entity: Entity) -> bool {
        self.elements.get(entity).is_some_and(|el| el.is_select_picker)
    }

    #[inline]
    pub fn tooltip_node(self, entity: Entity) -> Option<Entity> {
        self.elements.get(entity).and_then(|el| el.tooltip_node)
    }

    #[inline]
    pub fn tooltip_owner(self, entity: Entity) -> Option<Entity> {
        self.elements.get(entity).and_then(|el| el.tooltip_owner)
    }

    #[inline]
    pub fn default_summary(self, entity: Entity) -> Option<Entity> {
        self.elements.get(entity).and_then(|el| el.default_summary)
    }

    #[inline]
    pub fn default_summary_owner(self, entity: Entity) -> Option<Entity> {
        self.elements.get(entity).and_then(|el| el.default_summary_owner)
    }

    #[inline]
    pub fn prompt_image(self, entity: Entity) -> Option<Entity> {
        self.elements.get(entity).and_then(|el| el.prompt_image)
    }

    #[inline]
    pub fn prompt_image_owner(self, entity: Entity) -> Option<Entity> {
        self.elements.get(entity).and_then(|el| el.prompt_image_owner)
    }

    #[inline]
    pub fn item_key(self, entity: Entity) -> Option<&'a UISelectionKey> {
        self.elements.get(entity).and_then(|el| el.item_key.as_ref())
    }

    #[inline]
    pub fn item_depth(self, entity: Entity) -> Option<u32> {
        self.elements.get(entity).and_then(|el| el.item_depth)
    }

    #[inline]
    pub fn item_expanded(self, entity: Entity) -> Option<bool> {
        self.elements.get(entity).and_then(|el| el.item_expanded)
    }

    #[inline]
    pub fn table_sort(self, entity: Entity) -> Option<bool> {
        self.elements.get(entity).and_then(|el| el.table_sort)
    }

    #[inline]
    pub fn date_field(self, entity: Entity) -> Option<&'a DateField> {
        self.controls.get(entity).and_then(|c| c.date_field.as_deref())
    }

    #[inline]
    pub fn file_selection(self, entity: Entity) -> Option<&'a FileSelection> {
        self.controls.get(entity).and_then(|c| c.file_selection.as_deref())
    }

    #[inline]
    pub(crate) fn line_height(self, style: &ComputedStyle, font_size: f32) -> f32 {
        line_height_in(self.fonts, style, font_size, self.device_ratio)
    }

    #[inline]
    pub(crate) fn device_ratio(self) -> f32 {
        self.device_ratio
    }

    #[inline]
    pub(crate) fn on_device_pixels(self, length: f32) -> f32 {
        on_device_pixels(length, self.device_ratio)
    }

    #[inline]
    pub(crate) fn character_width(self, style: &ComputedStyle, font_size: f32) -> f32 {
        character_width_in(self.fonts, style, font_size)
    }

    /// Walk the mounted tree depth-first and return the first matching element.
    pub fn query_selector(self, selector: &str) -> Option<Entity> {
        let selectors = acacia_ui_style::parse_selector_list(selector).ok()?;
        self.pre_order()
            .find(|&entity| self.is_element(entity) && selectors.iter().any(|s| s.matches(&self, entity)))
    }
}

/// Pre-order DFS iterator over a UI document's [`Children`] hierarchy.
pub struct PreOrderIter<'a, 'w> {
    children: ComponentRef<'a, 'w, Children>,
    stack: Vec<Entity>,
}

impl Iterator for PreOrderIter<'_, '_> {
    type Item = Entity;

    fn next(&mut self) -> Option<Entity> {
        let entity = self.stack.pop()?;
        if let Some(children) = self.children.get(entity) {
            self.stack.extend(children.0.iter().copied().rev());
        }
        Some(entity)
    }
}

/// Collect a document subtree in pre-order DFS directly from a [`World`].
pub(crate) fn collect_pre_order(world: &World, root: Entity) -> Vec<Entity> {
    if !world.is_alive(root) {
        return Vec::new();
    }
    let children = world.component_view::<Children>();
    let mut out = Vec::with_capacity(32);
    let mut stack = vec![root];
    while let Some(entity) = stack.pop() {
        out.push(entity);
        if let Some(kids) = children.get(entity) {
            stack.extend(kids.0.iter().copied().rev());
        }
    }
    out
}

/// Parent UI element of `entity` within the canvas rooted at `root`, directly
/// from a [`World`].
pub fn ui_parent(world: &World, root: Entity, entity: Entity) -> Option<Entity> {
    if entity == root {
        return None;
    }
    let parent = world.get::<Parent>(entity)?.0;
    world.get::<UIElement>(parent).is_some().then_some(parent)
}

/// Direct children of `entity` directly from a [`World`].
pub(crate) fn ui_children(world: &World, entity: Entity) -> Vec<Entity> {
    world
        .get::<Children>(entity)
        .map(|c| c.0.iter().copied().collect())
        .unwrap_or_default()
}
