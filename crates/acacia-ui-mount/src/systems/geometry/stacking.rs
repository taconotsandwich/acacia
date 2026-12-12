//! Canonical CSS stacking contexts, Appendix E 7-step paint order, and clip
//! chains shared between drawing and hit testing so visual paint and pointer
//! hit testing agree in every case.

use std::collections::HashMap;

use acacia_ui_api::UiBlendMode;
use acacia_ui_layout::LayoutTree;
use acacia_ui_paint::ClipShape;
use acacia_ui_style::{
    BackgroundImage, ClipPath, ComputedStyle, Display, Float, Isolation, MaterialSource, Perspective, PointerEvents,
    Position, PseudoElement, Scale, Translate, ZIndex,
};

use super::boxes::{containing_block_width, has_nonzero_radii, padding_paint_box};
use super::clip_path::{clip_path_shape, transform_clip_shape};
use crate::canvas_state::InlineLayoutState;
use crate::mounted::MountedDom;
use crate::mounted::generated::GeneratedBoxes;
use crate::systems::coordinates::{
    ChildSpace, NodeCoordinates, field_clip_rect, generated_box_coordinates, node_coordinates,
};

/// Identity of a box participating in CSS Appendix E stacking and hit-testing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BoxKey {
    Element(u32),
    Generated { owner: u32, slot: PseudoElement },
}

#[derive(Debug, Clone, PartialEq)]
pub struct ActiveClip {
    pub owner_depth: usize,
    pub shape: ClipShape,
}

#[derive(Debug, Clone)]
pub struct NodePlacement {
    pub idx: u32,
    pub coordinates: NodeCoordinates,
    pub local_clips: Vec<ClipShape>,
    pub content_clips: Vec<ClipShape>,
    pub reachable: bool,
}

#[derive(Debug, Clone)]
pub struct GeneratedBoxPlacement {
    pub owner: u32,
    pub slot: PseudoElement,
    pub coordinates: NodeCoordinates,
    pub clips: Vec<ClipShape>,
    pub clip_path: Option<ClipShape>,
    pub reachable: bool,
}

#[derive(Debug, Clone)]
pub enum BlockEntry {
    Element(NodePlacement),
    Generated(GeneratedBoxPlacement),
}

#[derive(Debug, Clone)]
pub enum FloatEntry {
    Element(PaintScope),
    Generated(GeneratedBoxPlacement),
}

#[derive(Debug, Clone)]
pub enum InlineEntry {
    OwnerDirectText(NodePlacement),
    TextNode(NodePlacement),
    InlineElement {
        node: NodePlacement,
        children: Vec<InlineEntry>,
    },
    AtomicInline(PaintScope),
    Generated(GeneratedBoxPlacement),
}

#[derive(Debug, Clone)]
pub enum Step6Entry {
    Positioned(Box<PaintScope>),
    StackingContext(Box<StackingContextPlan>),
    Generated(Box<GeneratedBoxPlacement>),
}

/// Borrowed per-canvas inputs required to build an Appendix E stacking-context plan.
pub struct StackingSources<'a> {
    pub tree: MountedDom<'a>,
    pub layout_tree: &'a LayoutTree,
    pub inline_layout: &'a InlineLayoutState,
    pub generated: Option<&'a GeneratedBoxes>,
    pub compositor_opacity: Option<&'a HashMap<u32, f32>>,
}

#[derive(Debug, Clone)]
pub enum StackingChildContent {
    Element(StackingContextPlan),
    Generated(GeneratedBoxPlacement),
}

#[derive(Debug, Clone)]
pub struct StackingChild {
    pub z_index: i32,
    pub seq: usize,
    pub content: StackingChildContent,
}

#[derive(Debug, Clone)]
pub struct PaintScope {
    pub root: NodePlacement,
    pub blocks: Vec<BlockEntry>,
    pub floats: Vec<FloatEntry>,
    pub inlines: Vec<InlineEntry>,
    pub step6: Vec<Step6Entry>,
}

#[derive(Debug, Clone)]
pub struct StackingContextPlan {
    pub parent_clips: Vec<ClipShape>,
    pub clip_path: Option<ClipShape>,
    pub scope: PaintScope,
    pub neg_stacking: Vec<StackingChild>,
    pub pos_stacking: Vec<StackingChild>,
}

/// Effective opacity for `idx`, preferring compositor override if active.
pub fn effective_opacity(style: &ComputedStyle, compositor_opacity: Option<&HashMap<u32, f32>>, idx: u32) -> f32 {
    compositor_opacity
        .and_then(|map| map.get(&idx).copied())
        .unwrap_or(style.opacity)
}

/// Whether `style` carries any non-`none` transform or individual transform.
pub fn has_non_identity_transform(style: &ComputedStyle) -> bool {
    !style.transform.is_none()
        || style.translate != Translate::default()
        || style.scale != Scale::default()
        || style.rotate.radians() != 0.0
}

/// Whether `style` establishes a containing block for `position: fixed`.
pub fn establishes_fixed_containing_block(style: &ComputedStyle) -> bool {
    has_non_identity_transform(style)
        || style.perspective != Perspective::None
        || !style.filter.is_none()
        || !style.backdrop_filter.is_none()
}

/// Whether `style` establishes a containing block for `position: absolute`.
pub fn establishes_abs_containing_block(style: &ComputedStyle) -> bool {
    style.position != Position::Static || establishes_fixed_containing_block(style)
}

/// Walk past `display: contents` wrappers to inspect the effective layout parent.
pub fn is_flex_or_grid_item(tree: MountedDom<'_>, idx: u32) -> bool {
    let mut current = tree.parent(idx);
    while let Some(parent_idx) = current {
        let style = tree.style(parent_idx);
        if style.display == Display::Contents {
            current = tree.parent(parent_idx);
            continue;
        }
        return matches!(
            style.display,
            Display::Flex | Display::InlineFlex | Display::Grid | Display::InlineGrid
        );
    }
    false
}

/// Effective CSS `z-index`, ignoring `z-index` on static non-flex/grid items.
pub fn effective_z_index(style: &ComputedStyle, in_flex_or_grid: bool) -> Option<i32> {
    if style.position == Position::Static && !in_flex_or_grid {
        return None;
    }
    match style.z_index {
        ZIndex::Auto => None,
        ZIndex::Integer(value) => Some(value),
    }
}

/// Whether `style` triggers a CSS Backdrop Root boundary.
pub fn is_backdrop_root(style: &ComputedStyle, opacity: f32, has_material: bool) -> bool {
    has_material
        || opacity < 1.0
        || !style.filter.is_none()
        || !style.backdrop_filter.is_none()
        || !matches!(style.mask_image, BackgroundImage::None)
        || style.mix_blend_mode != UiBlendMode::Normal
        || style.isolation == Isolation::Isolate
        || has_non_identity_transform(style)
        || style.perspective != Perspective::None
        || style.clip_path != ClipPath::None
}

/// Whether `idx` establishes a new CSS stacking context.
pub fn forms_stacking_context(
    tree: MountedDom<'_>,
    idx: u32,
    is_root: bool,
    compositor_opacity: Option<&HashMap<u32, f32>>,
) -> bool {
    if is_root {
        return true;
    }
    let style = tree.style(idx);
    let opacity = effective_opacity(style, compositor_opacity, idx);
    let has_material = tree.material_source(idx) != MaterialSource::None;
    if is_backdrop_root(style, opacity, has_material) {
        return true;
    }
    if matches!(style.position, Position::Fixed | Position::Sticky) {
        return true;
    }
    if matches!(style.position, Position::Relative | Position::Absolute) && style.z_index != ZIndex::Auto {
        return true;
    }
    is_flex_or_grid_item(tree, idx) && style.z_index != ZIndex::Auto
}

/// Whether `owner`'s generated `::before`/`::after` child is a flex or grid item
/// (walking past `display: contents` when `owner` itself is `display: contents`).
pub fn owner_makes_pseudo_flex_or_grid_item(tree: MountedDom<'_>, owner: u32) -> bool {
    let mut current = Some(owner);
    while let Some(idx) = current {
        let style = tree.style(idx);
        if style.display == Display::Contents {
            current = tree.parent(idx);
            continue;
        }
        return matches!(
            style.display,
            Display::Flex | Display::InlineFlex | Display::Grid | Display::InlineGrid
        );
    }
    false
}

/// Whether a generated `::before`/`::after` box establishes a stacking context.
pub fn generated_forms_stacking_context(style: &ComputedStyle, in_flex_or_grid: bool) -> bool {
    if is_backdrop_root(style, style.opacity, false) {
        return true;
    }
    if matches!(style.position, Position::Fixed | Position::Sticky) {
        return true;
    }
    if matches!(style.position, Position::Relative | Position::Absolute) && style.z_index != ZIndex::Auto {
        return true;
    }
    in_flex_or_grid && style.z_index != ZIndex::Auto
}

/// Whether a `::before`/`::after` pseudo can collapse into an inline-text run
/// inside an IFC instead of retaining its own `GeneratedBox` taffy node.
pub(crate) fn pseudo_fits_inline_text_only(style: &ComputedStyle, in_flex_or_grid: bool) -> bool {
    style.display == Display::Inline
        && style.position == Position::Static
        && style.float == Float::None
        && !generated_forms_stacking_context(style, in_flex_or_grid)
        && style.content.text().is_some()
}

/// Whether any descendant of `root` before an inner backdrop-root barrier reads
/// the backdrop (via `backdrop-filter` or `mix-blend-mode`).
pub fn subtree_reads_backdrop(tree: MountedDom<'_>, root: u32, compositor_opacity: Option<&HashMap<u32, f32>>) -> bool {
    for &child in tree.visual_children(root) {
        if tree.is_open_popup(child) {
            continue;
        }
        let style = tree.style(child);
        if style.display == Display::None {
            continue;
        }
        if !style.backdrop_filter.is_none() || style.mix_blend_mode != UiBlendMode::Normal {
            return true;
        }
        let opacity = effective_opacity(style, compositor_opacity, child);
        let has_material = tree.material_source(child) != MaterialSource::None;
        if is_backdrop_root(style, opacity, has_material) {
            // Child isolates its own descendants from `root`.
            continue;
        }
        if subtree_reads_backdrop(tree, child, compositor_opacity) {
            return true;
        }
    }
    false
}

/// Overflow clip shape in canvas space for `style` at `coordinates`.
///
/// CSS Overflow clips to the padding box, inset from the border edge and
/// rounded by the padding box's inset elliptical radii when both axes clip.
pub fn overflow_clip_shape(style: &ComputedStyle, coordinates: &NodeCoordinates, cb_width: f32) -> Option<ClipShape> {
    let layout = coordinates.border_box;
    let pad_box = padding_paint_box(style, &layout, cb_width);
    let pad_rect = [pad_box.rect.x, pad_box.rect.y, pad_box.rect.width, pad_box.rect.height];
    let local = style.overflow().clip_box(pad_rect)?;
    let shape =
        if style.overflow().x.clips() && style.overflow().y.clips() && has_nonzero_radii(pad_box.elliptical_radii) {
            ClipShape::rounded_rect(local, pad_box.elliptical_radii)
        } else {
            ClipShape::Rect(local)
        };
    Some(transform_clip_shape(shape, coordinates.transform))
}

#[derive(Clone, Copy)]
struct TraversalCb {
    tree_depth: usize,
    abs_cb_depth: usize,
    fixed_cb_depth: Option<usize>,
}

fn filter_clips(clips: &[ActiveClip], position: Position, cb: TraversalCb) -> Vec<ActiveClip> {
    match position {
        Position::Static | Position::Relative | Position::Sticky => clips.to_vec(),
        Position::Absolute => clips
            .iter()
            .filter(|c| c.owner_depth <= cb.abs_cb_depth)
            .cloned()
            .collect(),
        Position::Fixed => clips
            .iter()
            .filter(|c| cb.fixed_cb_depth.is_some_and(|d| c.owner_depth <= d))
            .cloned()
            .collect(),
    }
}

fn clips_since(clips: &[ActiveClip], min_depth: usize) -> Vec<ClipShape> {
    clips
        .iter()
        .filter(|c| c.owner_depth >= min_depth)
        .map(|c| c.shape.clone())
        .collect()
}

fn is_inline_display(display: Display) -> bool {
    matches!(
        display,
        Display::Inline | Display::InlineBlock | Display::InlineFlex | Display::InlineGrid | Display::InlineTable
    )
}

struct CollectorContext<'a> {
    tree: MountedDom<'a>,
    layout_tree: &'a LayoutTree,
    inline_layout: &'a InlineLayoutState,
    generated: Option<&'a GeneratedBoxes>,
    compositor_opacity: Option<&'a HashMap<u32, f32>>,
    next_seq: usize,
}

impl<'a> CollectorContext<'a> {
    /// The clips `idx` puts over its own text and its descendants: its
    /// overflow clip, and a text field's [`field_clip_rect`], in canvas space.
    fn own_clips(
        &self,
        idx: u32,
        style: &ComputedStyle,
        coordinates: &NodeCoordinates,
        cb_width: f32,
    ) -> impl Iterator<Item = ClipShape> + use<> {
        let field = self
            .tree
            .live_node(idx)
            .and_then(|live| live.state().taffy_node)
            .and_then(|node| field_clip_rect(self.tree, self.layout_tree, idx, node, coordinates.border_box))
            .map(|rect| {
                transform_clip_shape(
                    ClipShape::Rect([rect.x, rect.y, rect.width, rect.height]),
                    coordinates.transform,
                )
            });
        overflow_clip_shape(style, coordinates, cb_width)
            .into_iter()
            .chain(field)
    }

    fn next_seq(&mut self) -> usize {
        let seq = self.next_seq;
        self.next_seq += 1;
        seq
    }

    fn collect_stacking_context(
        &mut self,
        idx: u32,
        parent_space: ChildSpace,
        parent_clips: &[ActiveClip],
        cb: TraversalCb,
        reachable: bool,
    ) -> Option<StackingContextPlan> {
        let style = self.tree.style(idx);
        if style.display == Display::None {
            return None;
        }
        let coordinates = node_coordinates(self.tree, self.layout_tree, self.inline_layout, idx, parent_space)?;
        let sc_depth = cb.tree_depth;

        let filtered_parent_clips = filter_clips(parent_clips, style.position, cb);
        let parent_shapes = filtered_parent_clips
            .iter()
            .map(|c| c.shape.clone())
            .collect::<Vec<_>>();

        let border = coordinates.border_box;
        let clip_path = clip_path_shape(style, [border.x, border.y, border.width, border.height])
            .map(|shape| transform_clip_shape(shape, coordinates.transform));

        // Clips below `sc_depth` were already applied before entering `sc_root`;
        // only overflow clips added from `sc_depth` onwards live inside this
        // stacking context (while `sc_root`'s own `clip-path` is tracked via
        // `StackingContextPlan::clip_path`).
        let mut descendant_clips = filtered_parent_clips;
        let cb_width = containing_block_width(self.tree, self.layout_tree, idx, border.width);
        for shape in self.own_clips(idx, style, &coordinates, cb_width) {
            descendant_clips.push(ActiveClip {
                owner_depth: sc_depth,
                shape,
            });
        }

        let placement = NodePlacement {
            idx,
            coordinates,
            local_clips: Vec::new(),
            content_clips: clips_since(&descendant_clips, sc_depth),
            reachable: reachable && style.pointer_events != PointerEvents::None,
        };

        let mut scope = PaintScope {
            root: placement.clone(),
            blocks: Vec::new(),
            floats: Vec::new(),
            inlines: Vec::new(),
            step6: Vec::new(),
        };
        let mut neg_stacking = Vec::new();
        let mut pos_stacking = Vec::new();

        let next_cb = TraversalCb {
            tree_depth: sc_depth + 1,
            abs_cb_depth: if establishes_abs_containing_block(style) {
                sc_depth
            } else {
                cb.abs_cb_depth
            },
            fixed_cb_depth: if establishes_fixed_containing_block(style) {
                Some(sc_depth)
            } else {
                cb.fixed_cb_depth
            },
        };
        let child_space = ChildSpace::from(coordinates);
        let child_reachable = reachable;
        let content_min_depth = sc_depth;

        self.push_pseudo(
            idx,
            PseudoElement::Before,
            child_space,
            &descendant_clips,
            next_cb,
            child_reachable,
            content_min_depth,
            &mut scope,
            None,
            &mut neg_stacking,
            &mut pos_stacking,
        );

        if self.tree.node(idx).is_element() {
            scope.inlines.push(InlineEntry::OwnerDirectText(placement.clone()));
        }

        self.collect_children_into(
            idx,
            child_space,
            &descendant_clips,
            next_cb,
            child_reachable,
            content_min_depth,
            &mut scope,
            &mut neg_stacking,
            &mut pos_stacking,
        );

        self.push_pseudo(
            idx,
            PseudoElement::After,
            child_space,
            &descendant_clips,
            next_cb,
            child_reachable,
            content_min_depth,
            &mut scope,
            None,
            &mut neg_stacking,
            &mut pos_stacking,
        );

        neg_stacking.sort_by_key(|child| (child.z_index, child.seq));
        pos_stacking.sort_by_key(|child| (child.z_index, child.seq));

        Some(StackingContextPlan {
            parent_clips: parent_shapes,
            clip_path,
            scope,
            neg_stacking,
            pos_stacking,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn collect_pseudo_scope(
        &mut self,
        idx: u32,
        coordinates: NodeCoordinates,
        parent_clips: &[ActiveClip],
        cb: TraversalCb,
        reachable: bool,
        sc_content_min_depth: usize,
        neg_stacking: &mut Vec<StackingChild>,
        pos_stacking: &mut Vec<StackingChild>,
    ) -> PaintScope {
        let style = self.tree.style(idx);
        let depth = cb.tree_depth;
        let filtered = filter_clips(parent_clips, style.position, cb);
        let local_clips = clips_since(&filtered, sc_content_min_depth);

        let mut descendant_clips = filtered;
        let cb_width = containing_block_width(self.tree, self.layout_tree, idx, coordinates.border_box.width);
        for shape in self.own_clips(idx, style, &coordinates, cb_width) {
            descendant_clips.push(ActiveClip {
                owner_depth: depth,
                shape,
            });
        }
        let content_clips = clips_since(&descendant_clips, sc_content_min_depth);

        let root = NodePlacement {
            idx,
            coordinates,
            local_clips,
            content_clips: content_clips.clone(),
            reachable: reachable && style.pointer_events != PointerEvents::None,
        };

        let mut scope = PaintScope {
            root: root.clone(),
            blocks: Vec::new(),
            floats: Vec::new(),
            inlines: Vec::new(),
            step6: Vec::new(),
        };

        let next_cb = TraversalCb {
            tree_depth: depth + 1,
            abs_cb_depth: if establishes_abs_containing_block(style) {
                depth
            } else {
                cb.abs_cb_depth
            },
            fixed_cb_depth: if establishes_fixed_containing_block(style) {
                Some(depth)
            } else {
                cb.fixed_cb_depth
            },
        };
        let child_space = ChildSpace::from(coordinates);
        let child_reachable = reachable;

        self.push_pseudo(
            idx,
            PseudoElement::Before,
            child_space,
            &descendant_clips,
            next_cb,
            child_reachable,
            sc_content_min_depth,
            &mut scope,
            None,
            neg_stacking,
            pos_stacking,
        );

        if self.tree.node(idx).is_element() {
            scope.inlines.push(InlineEntry::OwnerDirectText(root));
        }

        self.collect_children_into(
            idx,
            child_space,
            &descendant_clips,
            next_cb,
            child_reachable,
            sc_content_min_depth,
            &mut scope,
            neg_stacking,
            pos_stacking,
        );

        self.push_pseudo(
            idx,
            PseudoElement::After,
            child_space,
            &descendant_clips,
            next_cb,
            child_reachable,
            sc_content_min_depth,
            &mut scope,
            None,
            neg_stacking,
            pos_stacking,
        );

        scope
    }

    #[allow(clippy::too_many_arguments)]
    fn collect_children_into(
        &mut self,
        parent: u32,
        child_space: ChildSpace,
        clips: &[ActiveClip],
        cb: TraversalCb,
        reachable: bool,
        sc_content_min_depth: usize,
        scope: &mut PaintScope,
        neg_stacking: &mut Vec<StackingChild>,
        pos_stacking: &mut Vec<StackingChild>,
    ) {
        for &child in self.tree.visual_children(parent) {
            if self.tree.is_open_popup(child) {
                continue;
            }
            self.collect_descendant(
                child,
                child_space,
                clips,
                cb,
                reachable,
                sc_content_min_depth,
                scope,
                None,
                neg_stacking,
                pos_stacking,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn collect_descendant(
        &mut self,
        idx: u32,
        parent_space: ChildSpace,
        parent_clips: &[ActiveClip],
        cb: TraversalCb,
        reachable: bool,
        sc_content_min_depth: usize,
        scope: &mut PaintScope,
        inline_sink: Option<&mut Vec<InlineEntry>>,
        neg_stacking: &mut Vec<StackingChild>,
        pos_stacking: &mut Vec<StackingChild>,
    ) {
        let style = self.tree.style(idx);
        if style.display == Display::None {
            return;
        }
        let in_flex_grid = is_flex_or_grid_item(self.tree, idx);

        if forms_stacking_context(self.tree, idx, false, self.compositor_opacity) {
            let z = effective_z_index(style, in_flex_grid);
            let outer_prefix_clips: Vec<ActiveClip> = parent_clips
                .iter()
                .filter(|c| c.owner_depth >= sc_content_min_depth)
                .cloned()
                .collect();
            let seq = self.next_seq();
            if let Some(plan) = self.collect_stacking_context(idx, parent_space, &outer_prefix_clips, cb, reachable) {
                match z {
                    Some(v) if v < 0 => neg_stacking.push(StackingChild {
                        z_index: v,
                        seq,
                        content: StackingChildContent::Element(plan),
                    }),
                    Some(v) if v > 0 => pos_stacking.push(StackingChild {
                        z_index: v,
                        seq,
                        content: StackingChildContent::Element(plan),
                    }),
                    _ => scope.step6.push(Step6Entry::StackingContext(Box::new(plan))),
                }
            }
            return;
        }

        let Some(coordinates) = node_coordinates(self.tree, self.layout_tree, self.inline_layout, idx, parent_space)
        else {
            return;
        };

        // Non-stacking `position: relative | absolute` (`z-index: auto`) -> Step 6.
        if matches!(style.position, Position::Relative | Position::Absolute) {
            let sub = self.collect_pseudo_scope(
                idx,
                coordinates,
                parent_clips,
                cb,
                reachable,
                sc_content_min_depth,
                neg_stacking,
                pos_stacking,
            );
            scope.step6.push(Step6Entry::Positioned(Box::new(sub)));
            return;
        }

        // Non-positioned float -> Step 4.
        if style.float != Float::None {
            let sub = self.collect_pseudo_scope(
                idx,
                coordinates,
                parent_clips,
                cb,
                reachable,
                sc_content_min_depth,
                neg_stacking,
                pos_stacking,
            );
            scope.floats.push(FloatEntry::Element(sub));
            return;
        }

        // Atomic inline-level boxes (`inline-block`, `inline-flex`, `inline-grid`,
        // `inline-table`, and inline replaced elements) paint atomically in Step 5
        // unless blockified by flex/grid.
        if !in_flex_grid
            && self.tree.node(idx).is_element()
            && crate::systems::layout::replaced::is_atomic_inline(self.tree, idx)
        {
            let sub = self.collect_pseudo_scope(
                idx,
                coordinates,
                parent_clips,
                cb,
                reachable,
                sc_content_min_depth,
                neg_stacking,
                pos_stacking,
            );
            let entry = InlineEntry::AtomicInline(sub);
            if let Some(sink) = inline_sink {
                sink.push(entry);
            } else {
                scope.inlines.push(entry);
            }
            return;
        }

        let depth = cb.tree_depth;
        let filtered = filter_clips(parent_clips, style.position, cb);
        let local_clips = clips_since(&filtered, sc_content_min_depth);

        let mut descendant_clips = filtered;
        let cb_width = containing_block_width(self.tree, self.layout_tree, idx, coordinates.border_box.width);
        for shape in self.own_clips(idx, style, &coordinates, cb_width) {
            descendant_clips.push(ActiveClip {
                owner_depth: depth,
                shape,
            });
        }
        let content_clips = clips_since(&descendant_clips, sc_content_min_depth);

        let placement = NodePlacement {
            idx,
            coordinates,
            local_clips,
            content_clips: content_clips.clone(),
            reachable: reachable && style.pointer_events != PointerEvents::None,
        };

        let next_cb = TraversalCb {
            tree_depth: depth + 1,
            abs_cb_depth: if establishes_abs_containing_block(style) {
                depth
            } else {
                cb.abs_cb_depth
            },
            fixed_cb_depth: if establishes_fixed_containing_block(style) {
                Some(depth)
            } else {
                cb.fixed_cb_depth
            },
        };
        let child_space = ChildSpace::from(coordinates);
        let child_reachable = reachable;

        if self.tree.node(idx).is_text() {
            let entry = InlineEntry::TextNode(placement);
            if let Some(sink) = inline_sink {
                sink.push(entry);
            } else {
                scope.inlines.push(entry);
            }
            return;
        }

        if !in_flex_grid && style.display == Display::Inline {
            let mut inline_children = Vec::new();
            self.push_pseudo(
                idx,
                PseudoElement::Before,
                child_space,
                &descendant_clips,
                next_cb,
                child_reachable,
                sc_content_min_depth,
                scope,
                Some(&mut inline_children),
                neg_stacking,
                pos_stacking,
            );
            for &child in self.tree.visual_children(idx) {
                if self.tree.is_open_popup(child) {
                    continue;
                }
                self.collect_descendant(
                    child,
                    child_space,
                    &descendant_clips,
                    next_cb,
                    child_reachable,
                    sc_content_min_depth,
                    scope,
                    Some(&mut inline_children),
                    neg_stacking,
                    pos_stacking,
                );
            }
            self.push_pseudo(
                idx,
                PseudoElement::After,
                child_space,
                &descendant_clips,
                next_cb,
                child_reachable,
                sc_content_min_depth,
                scope,
                Some(&mut inline_children),
                neg_stacking,
                pos_stacking,
            );
            let entry = InlineEntry::InlineElement {
                node: placement,
                children: inline_children,
            };
            if let Some(sink) = inline_sink {
                sink.push(entry);
            } else {
                scope.inlines.push(entry);
            }
            return;
        }

        // In-flow non-positioned block-level box -> Step 3 background/borders, Step 5 direct text.
        scope.blocks.push(BlockEntry::Element(placement.clone()));
        self.push_pseudo(
            idx,
            PseudoElement::Before,
            child_space,
            &descendant_clips,
            next_cb,
            child_reachable,
            sc_content_min_depth,
            scope,
            None,
            neg_stacking,
            pos_stacking,
        );
        scope.inlines.push(InlineEntry::OwnerDirectText(placement));
        let first_child_block = scope.blocks.len();
        self.collect_children_into(
            idx,
            child_space,
            &descendant_clips,
            next_cb,
            child_reachable,
            sc_content_min_depth,
            scope,
            neg_stacking,
            pos_stacking,
        );
        if matches!(self.tree.style(idx).display, Display::Table | Display::InlineTable) {
            crate::systems::layout::order_table_layers(self.tree, idx, &mut scope.blocks[first_child_block..]);
        }
        self.push_pseudo(
            idx,
            PseudoElement::After,
            child_space,
            &descendant_clips,
            next_cb,
            child_reachable,
            sc_content_min_depth,
            scope,
            None,
            neg_stacking,
            pos_stacking,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn push_pseudo(
        &mut self,
        owner: u32,
        slot: PseudoElement,
        owner_space: ChildSpace,
        parent_clips: &[ActiveClip],
        cb: TraversalCb,
        reachable: bool,
        sc_content_min_depth: usize,
        scope: &mut PaintScope,
        inline_sink: Option<&mut Vec<InlineEntry>>,
        neg_stacking: &mut Vec<StackingChild>,
        pos_stacking: &mut Vec<StackingChild>,
    ) {
        let Some(generated) = self.generated else { return };
        let Some(box_) = generated.get(owner, slot) else { return };
        let style = &box_.computed_style;
        if style.display == Display::None {
            return;
        }
        let in_flex_grid = owner_makes_pseudo_flex_or_grid_item(self.tree, owner);
        let coordinates = generated_box_coordinates(
            self.tree,
            self.layout_tree,
            self.inline_layout,
            owner,
            box_,
            owner_space,
        );
        let filtered = filter_clips(parent_clips, style.position, cb);
        let clips = clips_since(&filtered, sc_content_min_depth);
        let border = coordinates.border_box;
        let clip_path = clip_path_shape(style, [border.x, border.y, border.width, border.height])
            .map(|shape| transform_clip_shape(shape, coordinates.transform));
        let placed = GeneratedBoxPlacement {
            owner,
            slot,
            coordinates,
            clips,
            clip_path,
            reachable: reachable && style.pointer_events != PointerEvents::None,
        };

        if generated_forms_stacking_context(style, in_flex_grid) {
            let z = effective_z_index(style, in_flex_grid);
            let seq = self.next_seq();
            match z {
                Some(v) if v < 0 => neg_stacking.push(StackingChild {
                    z_index: v,
                    seq,
                    content: StackingChildContent::Generated(placed),
                }),
                Some(v) if v > 0 => pos_stacking.push(StackingChild {
                    z_index: v,
                    seq,
                    content: StackingChildContent::Generated(placed),
                }),
                _ => scope.step6.push(Step6Entry::Generated(Box::new(placed))),
            }
            return;
        }

        if matches!(style.position, Position::Relative | Position::Absolute) {
            scope.step6.push(Step6Entry::Generated(Box::new(placed)));
            return;
        }

        if style.float != Float::None {
            scope.floats.push(FloatEntry::Generated(placed));
            return;
        }

        if !in_flex_grid && is_inline_display(style.display) {
            let entry = InlineEntry::Generated(placed);
            if let Some(sink) = inline_sink {
                sink.push(entry);
            } else {
                scope.inlines.push(entry);
            }
        } else {
            scope.blocks.push(BlockEntry::Generated(placed));
        }
    }
}

/// Build an Appendix E stacking-context plan rooted at `root`.
pub fn collect_stacking_context(
    sources: StackingSources<'_>,
    root: u32,
    space: ChildSpace,
    reachable: bool,
) -> Option<StackingContextPlan> {
    let mut ctx = CollectorContext {
        tree: sources.tree,
        layout_tree: sources.layout_tree,
        inline_layout: sources.inline_layout,
        generated: sources.generated,
        compositor_opacity: sources.compositor_opacity,
        next_seq: 0,
    };
    let cb = TraversalCb {
        tree_depth: 0,
        abs_cb_depth: 0,
        fixed_cb_depth: None,
    };
    ctx.collect_stacking_context(root, space, &[], cb, reachable)
}
