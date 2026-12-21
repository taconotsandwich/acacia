//! Inline formatting contexts (CSS 2.1 §9.4.2) laid out inside the box
//! tree's own layout pass.
//!
//! A node marked with [`LayoutTree::set_inline_context`] is a block-level
//! box whose content is lines. Breaking those lines needs text shaping,
//! which this crate does not hold, so the caller's [`InlineLayoutDelegate`]
//! formats them whenever the pass asks the box for a size. The delegate
//! sizes and places the atomic inline boxes among the node's children
//! through the [`InlineContext`] it is handed, so a paragraph, the
//! inline-blocks on its lines and whatever those hold are laid out in one
//! pass, at whatever width a flex, grid, table or block container offers.

use taffy::{
    AvailableSpace, AxisStaticEdge, AxisStaticPosition, BlockContext, Clear, Layout, LayoutInput, LayoutOutput,
    LayoutPartialTree, OofCandidate, OofCandidates, OofPositioningArea, Point, RequestedAxis, ResolveOrZero, RunMode,
    Size, SizingMode,
};

use super::taffy_view::LayoutTreeView;
use super::{LayoutTree, UINodeData};

/// What lays out a tree's leaves and inline formatting contexts during
/// [`LayoutTree::compute_with_inline`].
pub trait InlineLayoutDelegate {
    /// The content size of leaf `node`, as taffy's measure function: the
    /// dimensions already known, and the space available for the rest.
    fn measure(
        &mut self,
        known: Size<Option<f32>>,
        available: Size<AvailableSpace>,
        node: taffy::NodeId,
        data: Option<&mut UINodeData>,
        style: &taffy::Style,
    ) -> Size<f32>;

    /// Break the content of the inline formatting context `context.node()`
    /// into lines as wide as `context.width()` says, sizing its atomic
    /// inline children with [`InlineContext::layout_atomic`] and, when
    /// [`InlineContext::performs_layout`], placing them with
    /// [`InlineContext::place_atomic`]. Everything is in the context's
    /// content box.
    fn layout_inline(&mut self, context: &mut InlineContext<'_, '_, '_>) -> InlineOutput;
}

/// How wide the lines of an inline formatting context are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum InlineWidth {
    /// The box is this wide, and so is every line in it.
    Definite(f32),
    /// The box shrinks to its widest line, broken to fit this width
    /// (shrink-to-fit, CSS 2.1 §10.3.5).
    FitContent(f32),
    /// The narrowest the content can be: every soft wrap opportunity taken.
    MinContent,
    /// The widest the content can be: only forced breaks taken.
    MaxContent,
}

impl InlineWidth {
    /// The width lines are broken at.
    pub fn line_width(self) -> f32 {
        match self {
            Self::Definite(width) | Self::FitContent(width) => width.max(0.0),
            Self::MinContent => 0.0,
            Self::MaxContent => f32::INFINITY,
        }
    }
}

/// What formatting an inline formatting context gave.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct InlineOutput {
    /// The widest line, edges and atomic boxes included.
    pub width: f32,
    /// The height of the line boxes stacked.
    pub height: f32,
    /// The baseline of the first line box, from the box's top.
    pub first_baseline: Option<f32>,
    /// The baseline of the last line box, from the box's top.
    pub last_baseline: Option<f32>,
}

/// An atomic inline box (an inline-block, inline-flex, inline-grid,
/// inline-table or replaced element) laid out for a line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AtomicLayout {
    /// The border box size.
    pub size: [f32; 2],
    /// The margins around the border box, an `auto` one as zero (CSS 2.1
    /// §10.3.9, §10.6.2).
    pub margin: taffy::Rect<f32>,
    /// The baseline of its last line box (CSS 2.1 §10.8.1), from the top of
    /// its border box, when one is in normal flow inside it.
    pub last_baseline: Option<f32>,
    /// The first baseline layout reported for the box, from its top.
    pub first_baseline: Option<f32>,
}

/// One inline formatting context being laid out: its node, the width its
/// lines get, and access to its atomic inline children and to the floats
/// of the block formatting context it sits in.
pub struct InlineContext<'t, 'b, 'f> {
    tree: &'t mut LayoutTree,
    node: taffy::NodeId,
    inputs: LayoutInput,
    width: InlineWidth,
    /// Border and padding: where the content box sits in the border box.
    insets: taffy::Rect<f32>,
    floats: Option<&'b mut BlockContext<'f>>,
    /// Out-of-flow boxes inside each atomic child laid out last, still
    /// in that child's space.
    atomic_candidates: Vec<(taffy::NodeId, OofCandidates)>,
    /// Out-of-flow boxes inside the placed atomic children, in the
    /// context's border box.
    candidates: OofCandidates,
}

impl InlineContext<'_, '_, '_> {
    /// The context's node.
    pub fn node(&self) -> taffy::NodeId {
        self.node
    }

    /// The ECS entity the context's node was added for.
    pub fn entity(&self) -> acacia_core::Entity {
        self.tree.node(self.node).data.entity
    }

    /// How wide the lines are.
    pub fn width(&self) -> InlineWidth {
        self.width
    }

    /// Whether this layout is the one that places the boxes, rather than a
    /// measure of the size they take.
    pub fn performs_layout(&self) -> bool {
        self.inputs.run_mode == RunMode::PerformLayout
    }

    /// The size percentages inside the lines resolve against, where
    /// definite: the content box the context's own box sits in, which is
    /// what an anonymous block box hands its content (CSS 2.1 §9.2.1.1).
    pub fn containing_block(&self) -> Size<Option<f32>> {
        self.inputs.parent_size
    }

    /// Whether the block formatting context the lines sit in holds floats
    /// that may shorten them ([`InlineContext::float_band`]).
    pub fn beside_floats(&self) -> bool {
        self.floats.as_deref().is_some_and(BlockContext::has_floats)
    }

    /// Lay out the atomic inline box `child` for a line with `available`
    /// room for its margin box (infinite on a max-content line): an auto
    /// width shrinks to fit (CSS 2.1 §10.3.9), anything else keeps the size
    /// its style gives it.
    pub fn layout_atomic<D: InlineLayoutDelegate + ?Sized>(
        &mut self,
        delegate: &mut D,
        child: taffy::NodeId,
        available: f32,
    ) -> AtomicLayout {
        let parent_size = self.inputs.parent_size;
        let basis = parent_size.width;
        let style = &self.tree.node(child).style;
        let margin = style.margin.resolve_or_zero(basis, |_, _| 0.0);
        let width_tag = style.size.width.into_raw().tag();
        let stretch_height = style.size.height.is_stretch();
        let room = if available.is_finite() {
            (available - margin.left - margin.right).max(0.0)
        } else {
            f32::INFINITY
        };
        let mut view = LayoutTreeView {
            tree: &mut *self.tree,
            delegate,
        };
        let measure = |view: &mut LayoutTreeView<'_, D>, space: AvailableSpace| {
            view.compute_child_layout(
                child,
                LayoutInput {
                    run_mode: RunMode::ComputeSize,
                    sizing_mode: SizingMode::InherentSize,
                    axis: RequestedAxis::Horizontal,
                    known_dimensions: Size::NONE,
                    known_dimensions_are_definite: Size {
                        width: false,
                        height: false,
                    },
                    parent_size,
                    available_space: Size {
                        width: space,
                        height: AvailableSpace::MaxContent,
                    },
                    vertical_margins_are_collapsible: taffy::Line::FALSE,
                },
            )
            .size
            .width
        };
        let width = match width_tag {
            taffy::CompactLength::STRETCH_TAG if parent_size.width.is_some() => {
                (parent_size.width.unwrap_or(0.0) - margin.left - margin.right).max(0.0)
            }
            taffy::CompactLength::MIN_CONTENT_TAG => measure(&mut view, AvailableSpace::MinContent),
            taffy::CompactLength::MAX_CONTENT_TAG => measure(&mut view, AvailableSpace::MaxContent),
            taffy::CompactLength::AUTO_TAG | taffy::CompactLength::FIT_CONTENT_KEYWORD_TAG => {
                let max_content = measure(&mut view, AvailableSpace::MaxContent);
                if max_content <= room {
                    max_content
                } else {
                    measure(&mut view, AvailableSpace::MinContent).max(room)
                }
            }
            _ if room.is_finite() => measure(&mut view, AvailableSpace::Definite(room)),
            _ => measure(&mut view, AvailableSpace::MaxContent),
        };
        let known_height = if stretch_height {
            parent_size.height.map(|h| (h - margin.top - margin.bottom).max(0.0))
        } else {
            None
        };
        // The box is laid out in full even when the context is only being
        // measured: the line it sits on aligns to its last line box, which
        // only a full layout places (taffy does the same for a flex item's
        // baseline).
        let mut output = view.compute_child_layout(
            child,
            LayoutInput {
                run_mode: RunMode::PerformLayout,
                sizing_mode: SizingMode::InherentSize,
                axis: RequestedAxis::Both,
                known_dimensions: Size {
                    width: Some(width),
                    height: known_height,
                },
                known_dimensions_are_definite: Size {
                    width: true,
                    height: known_height.is_some(),
                },
                parent_size,
                available_space: Size {
                    width: AvailableSpace::Definite(width),
                    height: AvailableSpace::MaxContent,
                },
                vertical_margins_are_collapsible: taffy::Line::FALSE,
            },
        );
        let candidates = output.oof_candidates.take();
        self.atomic_candidates.retain(|(node, _)| *node != child);
        if self.performs_layout() && !candidates.is_empty() {
            self.atomic_candidates.push((child, candidates));
        }
        let last_baseline = {
            let entry = self.tree.node(child);
            let is_table = entry.table.is_some();
            let block_scroll = !is_table
                && matches!(entry.style.display, taffy::Display::Block | taffy::Display::FlowRoot)
                && entry.style.overflow.y.is_scroll_container();
            if block_scroll {
                Some(output.size.height + margin.bottom)
            } else {
                self.tree
                    .last_baseline(child)
                    .or_else(|| (!is_table && output.baselines.first.is_none()).then_some(output.size.height + margin.bottom))
            }
        };
        AtomicLayout {
            size: [output.size.width, output.size.height],
            margin,
            last_baseline,
            first_baseline: output.baselines.first,
        }
    }

    /// Put the atomic inline box `child`, laid out by
    /// [`InlineContext::layout_atomic`], with its border box at `location`
    /// in the context's content box.
    pub fn place_atomic(&mut self, child: taffy::NodeId, location: [f32; 2], size: [f32; 2]) {
        let basis = self.inputs.parent_size.width;
        let location = Point {
            x: self.insets.left + location[0],
            y: self.insets.top + location[1],
        };
        let entry = self.tree.node_mut(child);
        let style = &entry.style;
        entry.unrounded_layout = Layout {
            location,
            size: Size {
                width: size[0],
                height: size[1],
            },
            border: style.border.resolve_or_zero(basis, |_, _| 0.0),
            padding: style.padding.resolve_or_zero(basis, |_, _| 0.0),
            margin: style.margin.resolve_or_zero(basis, |_, _| 0.0),
            ..entry.unrounded_layout
        };
        if let Some(index) = self.atomic_candidates.iter().position(|(node, _)| *node == child) {
            let (_, mut candidates) = self.atomic_candidates.swap_remove(index);
            candidates.translate(location);
            self.candidates.append(&mut candidates);
        }
    }

    /// The stretch of a line `height` tall at `y` in the content box that
    /// no float covers, as its start and width in the content box; `None`
    /// when no float reaches the line (CSS 2.1 §9.5: a line box next to a
    /// float is shortened).
    pub fn float_band(&self, y: f32, height: f32) -> Option<[f32; 2]> {
        let floats = self.floats.as_deref()?;
        let top = self.insets.top + y;
        let bottom = top + height.max(0.0);
        if !floats.has_active_floats(top) {
            return None;
        }
        let mut band: Option<(f32, f32)> = None;
        let mut after = None;
        loop {
            let slot = floats.find_content_slot(top, Clear::None, after);
            let Some(segment) = slot.segment_id else {
                break;
            };
            if slot.y >= bottom && band.is_some() {
                break;
            }
            let (start, end) = band.unwrap_or((f32::NEG_INFINITY, f32::INFINITY));
            band = Some((start.max(slot.x), end.min(slot.x + slot.width)));
            if slot.y >= bottom {
                break;
            }
            after = Some(segment);
        }
        band.map(|(start, end)| [start - self.insets.left, (end - start).max(0.0)])
    }
}

impl LayoutTree {
    /// Mark `node` as an inline formatting context: its size comes from the
    /// lines the [`InlineLayoutDelegate`] breaks its content into, and its
    /// children are the atomic inline boxes on those lines.
    pub fn set_inline_context(&mut self, node: taffy::NodeId, inline: bool) {
        let entry = self.node_mut(node);
        if entry.inline_context != inline {
            entry.inline_context = inline;
            entry.inline_last_baseline = None;
            self.mark_taffy_dirty(node);
        }
    }

    /// Whether `node` is an inline formatting context.
    pub fn is_inline_context(&self, node: taffy::NodeId) -> bool {
        self.node(node).inline_context
    }

    /// Compute layout, sizing leaves and inline formatting contexts through
    /// `delegate`.
    pub fn compute_with_inline<D: InlineLayoutDelegate + ?Sized>(&mut self, width: f32, height: f32, delegate: &mut D) {
        self.compute_root(width, height, delegate);
    }

    /// The baseline of the last line box in normal flow inside `node`, from
    /// the top of its border box, as its last layout placed them.
    fn last_baseline(&self, node: taffy::NodeId) -> Option<f32> {
        let entry = self.node(node);
        if entry.inline_context {
            return entry.inline_last_baseline;
        }
        if entry.table.is_some() {
            return None;
        }
        match entry.style.display {
            taffy::Display::Block | taffy::Display::FlowRoot => {
                if entry.style.overflow.y.is_scroll_container() {
                    return Some(entry.unrounded_layout.size.height + entry.unrounded_layout.margin.bottom);
                }
                if entry.children.is_empty() {
                    return entry.data.resolved_baseline;
                }
                entry.children.iter().rev().find_map(|&child| {
                    let child_entry = self.node(child);
                    let style = &child_entry.style;
                    if style.display == taffy::Display::None
                        || style.position.is_out_of_flow()
                        || style.float.is_floated()
                    {
                        return None;
                    }
                    self.last_baseline(child)
                        .map(|baseline| child_entry.unrounded_layout.location.y + baseline)
                })
            }
            taffy::Display::Flex | taffy::Display::Grid => {
                let mut last_inflow: Option<taffy::NodeId> = None;
                for &child in entry.children.iter().rev() {
                    let child_entry = self.node(child);
                    let style = &child_entry.style;
                    if style.display == taffy::Display::None || style.position.is_out_of_flow() {
                        continue;
                    }
                    last_inflow.get_or_insert(child);
                    if let Some(baseline) = self.last_baseline(child) {
                        return Some(child_entry.unrounded_layout.location.y + baseline);
                    }
                }
                last_inflow.map(|child| {
                    let child_entry = self.node(child);
                    child_entry.unrounded_layout.location.y + child_entry.unrounded_layout.size.height
                })
            }
            taffy::Display::None => None,
        }
    }
}

/// Lay out the inline formatting context `node` through the view's
/// delegate.
pub(super) fn compute_inline_layout<D: InlineLayoutDelegate + ?Sized>(
    view: &mut LayoutTreeView<'_, D>,
    node: taffy::NodeId,
    inputs: LayoutInput,
    mut floats: Option<&mut BlockContext<'_>>,
) -> LayoutOutput {
    let style = &view.tree.node(node).style;
    let basis = inputs.parent_size.width;
    let border = style.border.resolve_or_zero(basis, |_, _| 0.0);
    let padding = style.padding.resolve_or_zero(basis, |_, _| 0.0);
    let insets = border + padding;
    let inner = super::taffy_view::compute_node_inner_size(style, inputs);
    let width = match (inner.width, inputs.available_space.width) {
        (Some(width), _) => InlineWidth::Definite(width),
        (None, AvailableSpace::Definite(available)) => {
            let margin = style.margin.resolve_or_zero(basis, |_, _| 0.0);
            InlineWidth::FitContent((available - margin.left - margin.right - insets.left - insets.right).max(0.0))
        }
        (None, AvailableSpace::MinContent) => InlineWidth::MinContent,
        (None, AvailableSpace::MaxContent) => InlineWidth::MaxContent,
    };
    if let Some(floats) = floats.as_deref_mut() {
        floats.apply_content_box_inset([insets.left, insets.right]);
    }
    let perform = inputs.run_mode == RunMode::PerformLayout;
    let (lines, mut candidates) = {
        let mut context = InlineContext {
            tree: &mut *view.tree,
            node,
            inputs,
            width,
            insets,
            floats,
            atomic_candidates: Vec::new(),
            candidates: OofCandidates::new(),
        };
        let lines = view.delegate.layout_inline(&mut context);
        (lines, context.candidates)
    };
    let content_width = match width {
        InlineWidth::Definite(width) => width,
        InlineWidth::FitContent(available) if lines.width < available => {
            let mut probe = InlineContext {
                tree: &mut *view.tree,
                node,
                inputs: LayoutInput {
                    run_mode: RunMode::ComputeSize,
                    ..inputs
                },
                width: InlineWidth::MaxContent,
                insets,
                floats: None,
                atomic_candidates: Vec::new(),
                candidates: OofCandidates::new(),
            };
            if view.delegate.layout_inline(&mut probe).width > available {
                available
            } else {
                lines.width
            }
        }
        _ => lines.width,
    };
    let content = Size {
        width: content_width,
        height: inner.height.unwrap_or(lines.height),
    };
    let size = Size {
        width: inputs
            .known_dimensions
            .width
            .unwrap_or(content.width + insets.left + insets.right),
        height: inputs
            .known_dimensions
            .height
            .unwrap_or(content.height + insets.top + insets.bottom),
    };
    let baseline = |line: Option<f32>| line.map(|line| insets.top + line);
    if perform {
        view.tree.node_mut(node).inline_last_baseline = baseline(lines.last_baseline);
        let children = view.tree.node(node).children.clone();
        for (order, child) in children.into_iter().enumerate() {
            let child_style = &view.tree.node(child).style;
            if child_style.display == taffy::Display::None {
                view.tree.node_mut(child).unrounded_layout = Layout::with_order(order as u32);
                view.compute_child_layout(child, LayoutInput::HIDDEN);
            } else if child_style.position.is_out_of_flow() {
                // The static position of an out-of-flow box among the lines
                // is the start of the content box.
                candidates.push(OofCandidate {
                    node: child,
                    order: order as u32,
                    position: child_style.position,
                    static_position: Point {
                        x: AxisStaticPosition::from_edge(insets.left, AxisStaticEdge::Start),
                        y: AxisStaticPosition::from_edge(insets.top, AxisStaticEdge::Start),
                    },
                });
            }
        }
    }
    let mut output = LayoutOutput::from_sizes_and_baselines(
        size,
        taffy::Rect {
            left: 0.0,
            right: (padding.left + lines.width + padding.right).max(size.width - border.left - border.right),
            top: 0.0,
            bottom: (padding.top + lines.height + padding.bottom).max(size.height - border.top - border.bottom),
        },
        taffy::Baselines {
            first: baseline(lines.first_baseline),
            last: baseline(lines.last_baseline),
        },
    );
    output.margins_can_collapse_through = lines.height <= 0.0 && size.height <= 0.0;
    if perform {
        output.oof_candidates = candidates;
        output.oof_positioning_area = Some(OofPositioningArea {
            size: Size {
                width: (size.width - border.left - border.right).max(0.0),
                height: (size.height - border.top - border.bottom).max(0.0),
            },
            offset: Point {
                x: border.left,
                y: border.top,
            },
        });
    }
    output
}
