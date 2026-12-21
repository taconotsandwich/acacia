use taffy::prelude::*;
use taffy::{
    AlignContent, AlignItems, BlockContext, BoxGenerationMode, BoxSizing, CacheTree, Contain, ContainingBlockClaims,
    CoreStyle, DetailedGridInfo, DetailedLayoutInfo, Direction, GridAutoFlow, GridContainerStyle, JustifyContent,
    LayoutBlockContainer, LayoutContainingBlock, LayoutFlexboxContainer, LayoutGridContainer, LayoutInput,
    LayoutOutput, LayoutPartialTree, OofCandidates, Overflow, Point, Position, Rect, RunMode, Size,
    TraversePartialTree, TraverseTree, compute_block_layout, compute_cached_layout, compute_flexbox_layout,
    compute_grid_layout, compute_hidden_layout, compute_oof_layout,
};

use super::inline::{InlineLayoutDelegate, compute_inline_layout};
use super::{LayoutNode, LayoutTree};
use crate::calc_style::DeferredLimit;
use crate::table::TableRole;

#[derive(Clone, Copy)]
pub(super) struct LayoutNodeStyle<'a>(pub(super) &'a LayoutNode);

impl CoreStyle for LayoutNodeStyle<'_> {
    type CustomIdent = String;

    #[inline(always)]
    fn box_generation_mode(&self) -> BoxGenerationMode {
        self.0.style.box_generation_mode()
    }
    #[inline(always)]
    fn is_block(&self) -> bool {
        self.0.style.is_block()
    }
    #[inline(always)]
    fn is_compressible_replaced(&self) -> bool {
        self.0.style.is_compressible_replaced()
    }
    #[inline(always)]
    fn is_replaced(&self) -> bool {
        self.0.style.is_replaced()
    }
    #[inline(always)]
    fn box_sizing(&self) -> BoxSizing {
        self.0.style.box_sizing()
    }
    #[inline(always)]
    fn direction(&self) -> Direction {
        self.0.style.direction()
    }
    #[inline(always)]
    fn overflow(&self) -> Point<Overflow> {
        self.0.style.overflow()
    }
    #[inline(always)]
    fn scrollbar_width(&self) -> f32 {
        self.0.style.scrollbar_width()
    }
    #[inline(always)]
    fn position(&self) -> Position {
        self.0.style.position()
    }
    #[inline(always)]
    fn inset(&self) -> Rect<taffy::LengthPercentageAuto> {
        self.0.style.inset()
    }
    #[inline(always)]
    fn is_containing_block(&self) -> ContainingBlockClaims {
        let contain_fixed =
            self.0.style.contain.contains(Contain::LAYOUT) || self.0.style.contain.contains(Contain::PAINT);
        let fixed = self.0.establishes_fixed_containing_block || contain_fixed;
        ContainingBlockClaims {
            absolute: self.0.style.position.is_positioned() || fixed,
            fixed,
        }
    }
    #[inline(always)]
    fn size(&self) -> Size<taffy::Dimension> {
        self.0.style.size()
    }
    #[inline(always)]
    fn min_size(&self) -> Size<taffy::LengthPercentageAuto> {
        self.0.style.min_size()
    }
    #[inline(always)]
    fn max_size(&self) -> Size<taffy::LengthPercentageAuto> {
        self.0.style.max_size()
    }
    #[inline(always)]
    fn aspect_ratio(&self) -> Option<f32> {
        self.0.style.aspect_ratio()
    }
    #[inline(always)]
    fn margin(&self) -> Rect<taffy::LengthPercentageAuto> {
        self.0.style.margin()
    }
    #[inline(always)]
    fn padding(&self) -> Rect<taffy::LengthPercentage> {
        self.0.style.padding()
    }
    #[inline(always)]
    fn border(&self) -> Rect<taffy::LengthPercentage> {
        self.0.style.border()
    }
    #[inline(always)]
    fn contain(&self) -> Contain {
        self.0.style.contain()
    }
}

impl GridContainerStyle for LayoutNodeStyle<'_> {
    type Repetition<'b>
        = <taffy::Style as GridContainerStyle>::Repetition<'b>
    where
        Self: 'b;
    type TemplateTrackList<'b>
        = <taffy::Style as GridContainerStyle>::TemplateTrackList<'b>
    where
        Self: 'b;
    type AutoTrackList<'b>
        = <taffy::Style as GridContainerStyle>::AutoTrackList<'b>
    where
        Self: 'b;
    type TemplateLineNames<'b>
        = <taffy::Style as GridContainerStyle>::TemplateLineNames<'b>
    where
        Self: 'b;
    type GridTemplateAreas<'b>
        = <taffy::Style as GridContainerStyle>::GridTemplateAreas<'b>
    where
        Self: 'b;

    #[inline(always)]
    fn grid_template_rows(&self) -> Option<Self::TemplateTrackList<'_>> {
        self.0.style.grid_template_rows()
    }
    #[inline(always)]
    fn grid_template_columns(&self) -> Option<Self::TemplateTrackList<'_>> {
        self.0.style.grid_template_columns()
    }
    #[inline(always)]
    fn grid_auto_rows(&self) -> Self::AutoTrackList<'_> {
        self.0.style.grid_auto_rows()
    }
    #[inline(always)]
    fn grid_auto_columns(&self) -> Self::AutoTrackList<'_> {
        self.0.style.grid_auto_columns()
    }
    #[inline(always)]
    fn grid_auto_flow(&self) -> GridAutoFlow {
        self.0.style.grid_auto_flow()
    }
    #[inline(always)]
    fn gap(&self) -> Size<taffy::LengthPercentage> {
        self.0.style.gap()
    }
    #[inline(always)]
    fn align_content(&self) -> AlignContent {
        self.0.style.align_content()
    }
    #[inline(always)]
    fn justify_content(&self) -> JustifyContent {
        self.0.style.justify_content()
    }
    #[inline(always)]
    fn align_items(&self) -> AlignItems {
        self.0.style.align_items()
    }
    #[inline(always)]
    fn justify_items(&self) -> AlignItems {
        self.0.style.justify_items()
    }
    #[inline(always)]
    fn grid_template_areas(&self) -> Option<Self::GridTemplateAreas<'_>> {
        self.0.style.grid_template_areas()
    }
    #[inline(always)]
    fn grid_template_area_row_count(&self) -> u16 {
        self.0.style.grid_template_area_row_count()
    }
    #[inline(always)]
    fn grid_template_area_column_count(&self) -> u16 {
        self.0.style.grid_template_area_column_count()
    }
    #[inline(always)]
    fn grid_template_column_names(&self) -> Option<Self::TemplateLineNames<'_>> {
        self.0.style.grid_template_column_names()
    }
    #[inline(always)]
    fn grid_template_row_names(&self) -> Option<Self::TemplateLineNames<'_>> {
        self.0.style.grid_template_row_names()
    }
}

pub(super) struct LayoutTreeView<'t, D: ?Sized> {
    pub(super) tree: &'t mut LayoutTree,
    pub(super) delegate: &'t mut D,
}

pub(super) struct ChildIter<'a>(std::slice::Iter<'a, taffy::NodeId>);

impl Iterator for ChildIter<'_> {
    type Item = taffy::NodeId;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        self.0.next().copied()
    }
}

impl<D> LayoutTreeView<'_, D>
where
    D: InlineLayoutDelegate + ?Sized,
{
    fn flex_basis_parent_size(&self, node_id: taffy::NodeId, parent_size: Size<Option<f32>>) -> Option<f32> {
        let Some(parent_id) = self.tree.node(node_id).parent else {
            return parent_size.width;
        };
        let parent_style = &self.tree.node(parent_id).style;
        if parent_style.display == taffy::Display::Flex {
            match parent_style.flex_direction {
                taffy::FlexDirection::Row | taffy::FlexDirection::RowReverse => parent_size.width,
                taffy::FlexDirection::Column | taffy::FlexDirection::ColumnReverse => parent_size.height,
            }
        } else {
            parent_size.width
        }
    }

    pub(super) fn resolve_node_box(
        &mut self,
        node_id: taffy::NodeId,
        parent_size: Size<Option<f32>>,
        available_space: Size<AvailableSpace>,
    ) {
        if self.tree.node(node_id).calc.is_none() {
            return;
        }
        let flex_basis_parent = self.flex_basis_parent_size(node_id, parent_size);
        let (has_intrinsic, limits) = {
            let entry = self.tree.node_mut(node_id);
            let Some(calc) = entry.calc.as_deref() else {
                return;
            };
            calc.resolve_box(&mut entry.style, parent_size, flex_basis_parent);
            let run =
                calc.has_intrinsic_limits() && !entry.resolving_limits && entry.style.display != taffy::Display::None;
            (run, (calc.min_width, calc.max_width, calc.min_height, calc.max_height))
        };
        if has_intrinsic {
            self.resolve_intrinsic_limits(node_id, parent_size, available_space, limits);
        }
    }

    fn resolve_intrinsic_limits(
        &mut self,
        node_id: taffy::NodeId,
        parent_size: Size<Option<f32>>,
        available_space: Size<AvailableSpace>,
        (min_width, max_width, min_height, max_height): (
            Option<DeferredLimit>,
            Option<DeferredLimit>,
            Option<DeferredLimit>,
            Option<DeferredLimit>,
        ),
    ) {
        use taffy::ResolveOrZero;

        let (prev_min, prev_max, box_adj, margin) = {
            let entry = self.tree.node_mut(node_id);
            entry.resolving_limits = true;
            let style = &entry.style;
            let padding = style.padding.resolve_or_zero(parent_size.width, |_, _| 0.0);
            let border = style.border.resolve_or_zero(parent_size.width, |_, _| 0.0);
            let pb_sum = Size {
                width: padding.left + padding.right + border.left + border.right,
                height: padding.top + padding.bottom + border.top + border.bottom,
            };
            let box_adj = if style.box_sizing == BoxSizing::ContentBox {
                pb_sum
            } else {
                Size::ZERO
            };
            let margin = style.margin.resolve_or_zero(parent_size.width, |_, _| 0.0);
            (style.min_size, style.max_size, box_adj, margin)
        };

        let mut next_min = prev_min;
        let mut next_max = prev_max;

        let horizontal_intrinsic =
            min_width.is_some_and(DeferredLimit::is_intrinsic) || max_width.is_some_and(DeferredLimit::is_intrinsic);
        if horizontal_intrinsic {
            {
                let style = &mut self.tree.node_mut(node_id).style;
                style.min_size.width = taffy::LengthPercentageAuto::auto();
                style.max_size.width = taffy::LengthPercentageAuto::auto();
            }
            let mut min_c = None;
            let mut max_c = None;
            let probe_width = |view: &mut Self, space: AvailableSpace| -> f32 {
                view.compute_node_uncached(
                    node_id,
                    LayoutInput {
                        run_mode: RunMode::ComputeSize,
                        sizing_mode: taffy::SizingMode::ContentSize,
                        axis: taffy::RequestedAxis::Horizontal,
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
                    None,
                )
                .size
                .width
            };
            let mut eval_horizontal = |view: &mut Self, limit: DeferredLimit| -> Option<f32> {
                let outer = match limit {
                    DeferredLimit::Calc(_) | DeferredLimit::Stretch => return None,
                    DeferredLimit::MinContent => {
                        *min_c.get_or_insert_with(|| probe_width(view, AvailableSpace::MinContent))
                    }
                    DeferredLimit::MaxContent => {
                        *max_c.get_or_insert_with(|| probe_width(view, AvailableSpace::MaxContent))
                    }
                    DeferredLimit::FitContent => {
                        let avail = match available_space.width {
                            AvailableSpace::Definite(w) => AvailableSpace::Definite(w),
                            AvailableSpace::MinContent => AvailableSpace::MinContent,
                            AvailableSpace::MaxContent => parent_size
                                .width
                                .map_or(AvailableSpace::MaxContent, AvailableSpace::Definite),
                        };
                        match avail {
                            AvailableSpace::MinContent => {
                                *min_c.get_or_insert_with(|| probe_width(view, AvailableSpace::MinContent))
                            }
                            AvailableSpace::MaxContent => {
                                *max_c.get_or_insert_with(|| probe_width(view, AvailableSpace::MaxContent))
                            }
                            AvailableSpace::Definite(w) => {
                                let lo = *min_c.get_or_insert_with(|| probe_width(view, AvailableSpace::MinContent));
                                let hi = *max_c.get_or_insert_with(|| probe_width(view, AvailableSpace::MaxContent));
                                let stretch = (w - margin.left - margin.right).max(0.0);
                                lo.max(hi.min(stretch))
                            }
                        }
                    }
                };
                Some((outer - box_adj.width).max(0.0))
            };
            if let Some(px) = min_width.and_then(|limit| eval_horizontal(self, limit)) {
                next_min.width = taffy::LengthPercentageAuto::length(px);
            }
            if let Some(px) = max_width.and_then(|limit| eval_horizontal(self, limit)) {
                next_max.width = taffy::LengthPercentageAuto::length(px);
            }
            let style = &mut self.tree.node_mut(node_id).style;
            style.min_size.width = next_min.width;
            style.max_size.width = next_max.width;
        }

        let vertical_intrinsic =
            min_height.is_some_and(DeferredLimit::is_intrinsic) || max_height.is_some_and(DeferredLimit::is_intrinsic);
        if vertical_intrinsic {
            {
                let style = &mut self.tree.node_mut(node_id).style;
                style.min_size.height = taffy::LengthPercentageAuto::auto();
                style.max_size.height = taffy::LengthPercentageAuto::auto();
            }
            let mut min_c = None;
            let mut max_c = None;
            let probe_height = |view: &mut Self, space: AvailableSpace| -> f32 {
                view.compute_node_uncached(
                    node_id,
                    LayoutInput {
                        run_mode: RunMode::ComputeSize,
                        sizing_mode: taffy::SizingMode::ContentSize,
                        axis: taffy::RequestedAxis::Vertical,
                        known_dimensions: Size::NONE,
                        known_dimensions_are_definite: Size {
                            width: false,
                            height: false,
                        },
                        parent_size,
                        available_space: Size {
                            width: available_space.width,
                            height: space,
                        },
                        vertical_margins_are_collapsible: taffy::Line::FALSE,
                    },
                    None,
                )
                .size
                .height
            };
            let mut eval_vertical = |view: &mut Self, limit: DeferredLimit| -> Option<f32> {
                let outer = match limit {
                    DeferredLimit::Calc(_) | DeferredLimit::Stretch => return None,
                    DeferredLimit::MinContent => {
                        *min_c.get_or_insert_with(|| probe_height(view, AvailableSpace::MinContent))
                    }
                    DeferredLimit::MaxContent => {
                        *max_c.get_or_insert_with(|| probe_height(view, AvailableSpace::MaxContent))
                    }
                    DeferredLimit::FitContent => {
                        let avail = match available_space.height {
                            AvailableSpace::Definite(h) => AvailableSpace::Definite(h),
                            AvailableSpace::MinContent => AvailableSpace::MinContent,
                            AvailableSpace::MaxContent => parent_size
                                .height
                                .map_or(AvailableSpace::MaxContent, AvailableSpace::Definite),
                        };
                        match avail {
                            AvailableSpace::MinContent => {
                                *min_c.get_or_insert_with(|| probe_height(view, AvailableSpace::MinContent))
                            }
                            AvailableSpace::MaxContent => {
                                *max_c.get_or_insert_with(|| probe_height(view, AvailableSpace::MaxContent))
                            }
                            AvailableSpace::Definite(h) => {
                                let lo = *min_c.get_or_insert_with(|| probe_height(view, AvailableSpace::MinContent));
                                let hi = *max_c.get_or_insert_with(|| probe_height(view, AvailableSpace::MaxContent));
                                let stretch = (h - margin.top - margin.bottom).max(0.0);
                                lo.max(hi.min(stretch))
                            }
                        }
                    }
                };
                Some((outer - box_adj.height).max(0.0))
            };
            if let Some(px) = min_height.and_then(|limit| eval_vertical(self, limit)) {
                next_min.height = taffy::LengthPercentageAuto::length(px);
            }
            if let Some(px) = max_height.and_then(|limit| eval_vertical(self, limit)) {
                next_max.height = taffy::LengthPercentageAuto::length(px);
            }
            let style = &mut self.tree.node_mut(node_id).style;
            style.min_size.height = next_min.height;
            style.max_size.height = next_max.height;
        }

        let entry = self.tree.node_mut(node_id);
        entry.resolving_limits = false;
        if entry.style.min_size != prev_min || entry.style.max_size != prev_max {
            entry.cache.clear();
        }
    }

    fn resolve_container_and_children(&mut self, node_id: taffy::NodeId, inputs: LayoutInput) {
        let inner_size = compute_node_inner_size(&self.tree.node(node_id).style, inputs);
        let entry = self.tree.node_mut(node_id);
        if let Some(calc) = entry.calc.as_deref() {
            calc.resolve_container(&mut entry.style, inner_size);
        }
        let child_available = Size {
            width: inner_size
                .width
                .map_or(inputs.available_space.width, AvailableSpace::Definite),
            height: inner_size
                .height
                .map_or(inputs.available_space.height, AvailableSpace::Definite),
        };
        let child_count = entry.children.len();
        for i in 0..child_count {
            let child_id = self.tree.node(node_id).children[i];
            self.resolve_node_box(child_id, inner_size, child_available);
        }
    }

    fn resolve_oof_candidates_against(&mut self, candidates: &OofCandidates, size: Size<Option<f32>>) {
        let available = Size {
            width: size.width.map_or(AvailableSpace::MaxContent, AvailableSpace::Definite),
            height: size.height.map_or(AvailableSpace::MaxContent, AvailableSpace::Definite),
        };
        for &candidate in candidates.as_slice() {
            self.resolve_node_box(candidate.node, size, available);
        }
    }

    fn resolve_oof_candidates(&mut self, output: &LayoutOutput) {
        let Some(area) = output.oof_positioning_area else {
            return;
        };
        let oof_parent_size = Size {
            width: Some(area.size.width),
            height: Some(area.size.height),
        };
        self.resolve_oof_candidates_against(&output.oof_candidates, oof_parent_size);
    }

    /// Size leaf `node_id` through the delegate's measure, reporting the
    /// baseline set on the node or measured for its content.
    fn measure_leaf(&mut self, node_id: taffy::NodeId, inputs: LayoutInput) -> LayoutOutput {
        let LayoutNode { style, data, .. } = self.tree.node_mut(node_id);
        let delegate = &mut *self.delegate;
        let mut output = taffy::compute_leaf_layout(
            inputs,
            style,
            |_, _| 0.0,
            |known, available| delegate.measure(known, available, node_id, Some(&mut *data), style),
        );
        if output.baselines.first.is_none() {
            if let Some(baseline) = data.explicit_baseline {
                output.baselines = taffy::Baselines::from_first(Some(baseline));
            } else if let Some(content_baseline) = data.measured_baseline {
                use taffy::ResolveOrZero;
                let padding_top = style.padding.top.resolve_or_zero(inputs.parent_size.width, |_, _| 0.0);
                let border_top = style.border.top.resolve_or_zero(inputs.parent_size.width, |_, _| 0.0);
                output.baselines = taffy::Baselines::from_first(Some(padding_top + border_top + content_baseline));
            }
        }
        output
    }

    fn compute_node_uncached(
        &mut self,
        node_id: taffy::NodeId,
        inputs: LayoutInput,
        block_ctx: Option<&mut BlockContext<'_>>,
    ) -> LayoutOutput {
        let display_mode = self.tree.node(node_id).style.display;
        let has_children = self.child_count(node_id) > 0;
        if has_children && display_mode != taffy::Display::None {
            self.resolve_container_and_children(node_id, inputs);
        }

        let table = self
            .tree
            .node(node_id)
            .table
            .as_deref()
            .and_then(|slot| match slot.part.role {
                TableRole::Table(format) => Some(format),
                _ => None,
            });
        let mut output = if display_mode != taffy::Display::None && self.tree.node(node_id).inline_context {
            compute_inline_layout(self, node_id, inputs, block_ctx)
        } else if display_mode != taffy::Display::None
            && let Some(format) = table
        {
            super::table::compute_table_layout(self, node_id, inputs, format)
        } else {
            match (display_mode, has_children) {
                (taffy::Display::None, _) => {
                    self.clear_hoisted_children(node_id);
                    self.tree.node_mut(node_id).final_layout = Layout::with_order(0);
                    compute_hidden_layout(self, node_id)
                }
                (taffy::Display::Block, true) => compute_block_layout(self, node_id, inputs, block_ctx),
                (taffy::Display::FlowRoot, true) => compute_block_layout(self, node_id, inputs, None),
                (taffy::Display::Flex, true) => compute_flexbox_layout(self, node_id, inputs),
                (taffy::Display::Grid, true) => compute_grid_layout(self, node_id, inputs),
                (_, false) => {
                    self.clear_hoisted_children(node_id);
                    self.measure_leaf(node_id, inputs)
                }
            }
        };

        if has_children && let Some(baseline) = self.tree.node(node_id).data.explicit_baseline {
            output.baselines = taffy::Baselines::from_first(Some(baseline));
        }

        if inputs.run_mode == RunMode::PerformLayout {
            let mut deferred = OofCandidates::new();
            if output
                .oof_candidates
                .as_slice()
                .iter()
                .any(|candidate| self.tree.node(candidate.node).is_top_layer)
            {
                let all = output.oof_candidates.take();
                for &candidate in all.as_slice() {
                    if self.tree.node(candidate.node).is_top_layer {
                        deferred.push(candidate);
                    } else {
                        output.oof_candidates.push(candidate);
                    }
                }
            }
            self.resolve_oof_candidates(&output);
            compute_oof_layout(self, node_id, &mut output);
            if !deferred.is_empty() {
                output.oof_candidates.append(&mut deferred);
            }
            if self.tree.root == Some(node_id)
                && !output.oof_candidates.is_empty()
                && let Some([w, h]) = self.tree.viewport_size
            {
                let viewport = Size {
                    width: Some(w),
                    height: Some(h),
                };
                self.resolve_oof_candidates_against(&output.oof_candidates, viewport);
            }
        }

        output
    }

    fn compute_child_layout_inner(
        &mut self,
        node_id: taffy::NodeId,
        inputs: LayoutInput,
        block_ctx: Option<&mut BlockContext<'_>>,
    ) -> LayoutOutput {
        if inputs.run_mode == RunMode::PerformHiddenLayout {
            self.clear_hoisted_children(node_id);
            let node = self.tree.node_mut(node_id);
            node.final_layout = Layout::with_order(0);
            node.data.resolved_baseline = None;
            return compute_hidden_layout(self, node_id);
        }

        self.resolve_node_box(node_id, inputs.parent_size, inputs.available_space);

        // An inline formatting context beside floats shortens the lines the
        // floats reach, which the inputs do not record, so it is laid out
        // again each time rather than read back from the cache.
        let beside_floats =
            self.tree.node(node_id).inline_context && block_ctx.as_deref().is_some_and(BlockContext::has_floats);
        let output = if beside_floats {
            self.compute_node_uncached(node_id, inputs, block_ctx)
        } else {
            compute_cached_layout(self, node_id, inputs, |view, node_id, inputs| {
                view.compute_node_uncached(node_id, inputs, block_ctx)
            })
        };
        if inputs.run_mode == RunMode::PerformLayout {
            let data = &mut self.tree.node_mut(node_id).data;
            let changed = match (data.resolved_baseline, output.baselines.first) {
                (Some(prev), Some(next)) => (prev - next).abs() > f32::EPSILON,
                (None, None) => false,
                _ => true,
            };
            if changed {
                data.resolved_baseline = output.baselines.first;
                data.baseline_revision = data
                    .baseline_revision
                    .checked_add(1)
                    .expect("layout baseline revision exhausted");
            }
        }
        output
    }
}

impl<D: ?Sized> TraversePartialTree for LayoutTreeView<'_, D> {
    type ChildIter<'a>
        = ChildIter<'a>
    where
        Self: 'a;

    #[inline]
    fn child_ids(&self, parent_node_id: taffy::NodeId) -> Self::ChildIter<'_> {
        ChildIter(self.tree.node(parent_node_id).children.iter())
    }

    #[inline]
    fn child_count(&self, parent_node_id: taffy::NodeId) -> usize {
        self.tree.node(parent_node_id).children.len()
    }

    #[inline]
    fn get_child_id(&self, parent_node_id: taffy::NodeId, child_index: usize) -> taffy::NodeId {
        self.tree.node(parent_node_id).children[child_index]
    }
}

impl<D: ?Sized> TraverseTree for LayoutTreeView<'_, D> {}

impl<D> LayoutPartialTree for LayoutTreeView<'_, D>
where
    D: InlineLayoutDelegate + ?Sized,
{
    type CoreContainerStyle<'a>
        = LayoutNodeStyle<'a>
    where
        Self: 'a;

    type CustomIdent = String;

    #[inline]
    fn get_core_container_style(&self, node_id: taffy::NodeId) -> Self::CoreContainerStyle<'_> {
        LayoutNodeStyle(self.tree.node(node_id))
    }

    #[inline]
    fn set_unrounded_layout(&mut self, node_id: taffy::NodeId, layout: &Layout) {
        self.tree.node_mut(node_id).unrounded_layout = *layout;
    }

    #[inline]
    fn compute_child_layout(&mut self, node_id: taffy::NodeId, inputs: LayoutInput) -> LayoutOutput {
        self.compute_child_layout_inner(node_id, inputs, None)
    }
}

pub(super) fn compute_node_inner_size(style: &taffy::Style, inputs: LayoutInput) -> Size<Option<f32>> {
    use taffy::{MaybeResolve, ResolveOrZero};

    let parent_size = inputs.parent_size;
    let padding = style.padding.resolve_or_zero(parent_size.width, |_, _| 0.0);
    let border = style.border.resolve_or_zero(parent_size.width, |_, _| 0.0);
    let pb_sum = Size {
        width: padding.left + padding.right + border.left + border.right,
        height: padding.top + padding.bottom + border.top + border.bottom,
    };
    let gutter_x = if matches!(style.overflow.y, Overflow::Scroll) {
        style.scrollbar_width
    } else {
        0.0
    };
    let gutter_y = if matches!(style.overflow.x, Overflow::Scroll) {
        style.scrollbar_width
    } else {
        0.0
    };
    let content_inset = Size {
        width: pb_sum.width + gutter_x,
        height: pb_sum.height + gutter_y,
    };
    let box_adj = if style.box_sizing == BoxSizing::ContentBox {
        pb_sum
    } else {
        Size::ZERO
    };
    let apply_ar = |s: Size<Option<f32>>| match (s.width, s.height, style.aspect_ratio) {
        (Some(w), None, Some(r)) if r > 0.0 => Size {
            width: Some(w),
            height: Some(w / r),
        },
        (None, Some(h), Some(r)) if r > 0.0 => Size {
            width: Some(h * r),
            height: Some(h),
        },
        _ => s,
    };
    let add_adj = |s: Size<Option<f32>>| Size {
        width: s.width.map(|w| w + box_adj.width),
        height: s.height.map(|h| h + box_adj.height),
    };
    let min_size = add_adj(apply_ar(style.min_size.maybe_resolve(parent_size, |_, _| 0.0)));
    let max_size = add_adj(apply_ar(style.max_size.maybe_resolve(parent_size, |_, _| 0.0)));
    let clamp = |v: Option<f32>, lo: Option<f32>, hi: Option<f32>| {
        v.map(|x| {
            let x = hi.map_or(x, |h| x.min(h));
            lo.map_or(x, |l| x.max(l))
        })
    };
    let style_size = if inputs.sizing_mode == taffy::SizingMode::InherentSize {
        add_adj(apply_ar(style.size.maybe_resolve(parent_size, |_, _| 0.0)))
    } else {
        Size::NONE
    };
    let clamped_style = Size {
        width: clamp(style_size.width, min_size.width, max_size.width),
        height: clamp(style_size.height, min_size.height, max_size.height),
    };
    let min_max_definite = |lo: Option<f32>, hi: Option<f32>| match (lo, hi) {
        (Some(l), Some(h)) if h <= l => Some(l),
        _ => None,
    };
    let is_block_kind = matches!(style.display, taffy::Display::Block | taffy::Display::FlowRoot);
    let mut outer_width = inputs
        .known_dimensions
        .width
        .or(min_max_definite(min_size.width, max_size.width))
        .or(clamped_style.width);
    // A parent that shrink-wraps its content asks each child for its width
    // alone; only a layout at a definite stretch width fills the available one.
    let measures_content_width =
        inputs.run_mode == taffy::RunMode::ComputeSize && inputs.axis == taffy::RequestedAxis::Horizontal;
    if outer_width.is_none()
        && is_block_kind
        && style.float == taffy::Float::None
        && !measures_content_width
        && inputs.sizing_mode == taffy::SizingMode::InherentSize
        && let AvailableSpace::Definite(avail_w) = inputs.available_space.width
    {
        let m_left = style.margin.left.resolve_or_zero(parent_size.width, |_, _| 0.0);
        let m_right = style.margin.right.resolve_or_zero(parent_size.width, |_, _| 0.0);
        outer_width = clamp(
            Some((avail_w - m_left - m_right).max(0.0)),
            min_size.width,
            max_size.width,
        );
    }
    let outer_width = outer_width.map(|w| w.max(pb_sum.width));

    let known_height = if is_block_kind {
        inputs
            .known_dimensions
            .height
            .filter(|_| inputs.known_dimensions_are_definite.height)
    } else {
        inputs.known_dimensions.height
    };
    let outer_height = known_height
        .or(min_max_definite(min_size.height, max_size.height))
        .or(clamped_style.height)
        .map(|h| h.max(pb_sum.height));

    Size {
        width: outer_width.map(|w| (w - content_inset.width).max(0.0)),
        height: outer_height.map(|h| (h - content_inset.height).max(0.0)),
    }
}

impl<D> LayoutContainingBlock for LayoutTreeView<'_, D>
where
    D: InlineLayoutDelegate + ?Sized,
{
    type OofItemStyle<'a>
        = &'a taffy::Style
    where
        Self: 'a;

    #[inline]
    fn get_oof_item_style(&self, node_id: taffy::NodeId) -> Self::OofItemStyle<'_> {
        &self.tree.node(node_id).style
    }

    #[inline]
    fn clear_hoisted_children(&mut self, node_id: taffy::NodeId) {
        self.tree.node_mut(node_id).hoisted_children.clear();
    }

    #[inline]
    fn add_hoisted_children(&mut self, node_id: taffy::NodeId, hoisted: &[taffy::NodeId]) {
        self.tree.node_mut(node_id).hoisted_children.extend_from_slice(hoisted);
    }

    #[inline]
    fn get_detailed_layout_info(&self, node_id: taffy::NodeId) -> &DetailedLayoutInfo {
        &self.tree.node(node_id).detailed_layout_info
    }
}

impl<D> CacheTree for LayoutTreeView<'_, D>
where
    D: InlineLayoutDelegate + ?Sized,
{
    fn cache_get(&mut self, node_id: taffy::NodeId, input: &LayoutInput) -> Option<LayoutOutput> {
        self.tree.node_mut(node_id).cache.get(input)
    }

    fn cache_store(&mut self, node_id: taffy::NodeId, input: &LayoutInput, layout_output: LayoutOutput) {
        self.tree.node_mut(node_id).cache.store(input, layout_output);
    }

    fn cache_clear(&mut self, node_id: taffy::NodeId) {
        self.tree.node_mut(node_id).cache.clear();
    }
}

impl<D> LayoutBlockContainer for LayoutTreeView<'_, D>
where
    D: InlineLayoutDelegate + ?Sized,
{
    type BlockContainerStyle<'a>
        = &'a taffy::Style
    where
        Self: 'a;
    type BlockItemStyle<'a>
        = &'a taffy::Style
    where
        Self: 'a;

    #[inline]
    fn get_block_container_style(&self, node_id: taffy::NodeId) -> Self::BlockContainerStyle<'_> {
        &self.tree.node(node_id).style
    }

    #[inline]
    fn get_block_child_style(&self, child_node_id: taffy::NodeId) -> Self::BlockItemStyle<'_> {
        &self.tree.node(child_node_id).style
    }

    #[inline]
    fn compute_block_child_layout(
        &mut self,
        node_id: taffy::NodeId,
        inputs: LayoutInput,
        block_ctx: Option<&mut BlockContext<'_>>,
    ) -> LayoutOutput {
        self.compute_child_layout_inner(node_id, inputs, block_ctx)
    }
}

impl<D> LayoutFlexboxContainer for LayoutTreeView<'_, D>
where
    D: InlineLayoutDelegate + ?Sized,
{
    type FlexboxContainerStyle<'a>
        = &'a taffy::Style
    where
        Self: 'a;
    type FlexboxItemStyle<'a>
        = &'a taffy::Style
    where
        Self: 'a;

    #[inline]
    fn get_flexbox_container_style(&self, node_id: taffy::NodeId) -> Self::FlexboxContainerStyle<'_> {
        &self.tree.node(node_id).style
    }

    #[inline]
    fn get_flexbox_child_style(&self, child_node_id: taffy::NodeId) -> Self::FlexboxItemStyle<'_> {
        &self.tree.node(child_node_id).style
    }
}

impl<D> LayoutGridContainer for LayoutTreeView<'_, D>
where
    D: InlineLayoutDelegate + ?Sized,
{
    type GridContainerStyle<'a>
        = LayoutNodeStyle<'a>
    where
        Self: 'a;
    type GridItemStyle<'a>
        = &'a taffy::Style
    where
        Self: 'a;

    #[inline]
    fn get_grid_container_style(&self, node_id: taffy::NodeId) -> Self::GridContainerStyle<'_> {
        LayoutNodeStyle(self.tree.node(node_id))
    }

    #[inline]
    fn get_grid_child_style(&self, child_node_id: taffy::NodeId) -> Self::GridItemStyle<'_> {
        &self.tree.node(child_node_id).style
    }

    #[inline]
    fn set_detailed_grid_info(&mut self, node_id: taffy::NodeId, detailed_grid_info: DetailedGridInfo) {
        self.tree.node_mut(node_id).detailed_layout_info = DetailedLayoutInfo::Grid(Box::new(detailed_grid_info));
    }
}
