use taffy::prelude::*;
use taffy::{
    AlignContent, AlignItems, BlockContext, BoxGenerationMode, BoxSizing, CacheTree, Contain, ContainingBlockClaims,
    CoreStyle, DetailedGridInfo, DetailedLayoutInfo, Direction, GridAutoFlow, GridContainerStyle, JustifyContent,
    LayoutBlockContainer, LayoutContainingBlock, LayoutFlexboxContainer, LayoutGridContainer, LayoutInput,
    LayoutOutput, LayoutPartialTree, OofCandidates, Overflow, Point, Position, Rect, RunMode, Size,
    TraversePartialTree, TraverseTree, compute_block_layout, compute_cached_layout, compute_flexbox_layout,
    compute_grid_layout, compute_hidden_layout, compute_oof_layout,
};

use super::{LayoutNode, LayoutTree, UiNodeData};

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

pub(super) struct LayoutTreeView<'t, MeasureFunction> {
    pub(super) tree: &'t mut LayoutTree,
    pub(super) measure_function: MeasureFunction,
}

pub(super) struct ChildIter<'a>(std::slice::Iter<'a, taffy::NodeId>);

impl Iterator for ChildIter<'_> {
    type Item = taffy::NodeId;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        self.0.next().copied()
    }
}

impl<MeasureFunction> LayoutTreeView<'_, MeasureFunction>
where
    MeasureFunction: FnMut(LayoutInput, taffy::NodeId, Option<&mut UiNodeData>, &taffy::Style) -> LayoutOutput,
{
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

        let output = compute_cached_layout(self, node_id, inputs, |view, node_id, inputs| {
            let display_mode = view.tree.node(node_id).style.display;
            let has_children = view.child_count(node_id) > 0;

            let mut output = match (display_mode, has_children) {
                (taffy::Display::None, _) => {
                    view.clear_hoisted_children(node_id);
                    view.tree.node_mut(node_id).final_layout = Layout::with_order(0);
                    compute_hidden_layout(view, node_id)
                }
                (taffy::Display::Block, true) => compute_block_layout(view, node_id, inputs, block_ctx),
                (taffy::Display::FlowRoot, true) => compute_block_layout(view, node_id, inputs, None),
                (taffy::Display::Flex, true) => compute_flexbox_layout(view, node_id, inputs),
                (taffy::Display::Grid, true) => compute_grid_layout(view, node_id, inputs),
                (_, false) => {
                    view.clear_hoisted_children(node_id);
                    let node = view.tree.node_mut(node_id);
                    (view.measure_function)(inputs, node_id, Some(&mut node.data), &node.style)
                }
            };

            if has_children && let Some(baseline) = view.tree.node(node_id).data.explicit_baseline {
                output.baselines = taffy::Baselines::from_first(Some(baseline));
            }

            if inputs.run_mode == RunMode::PerformLayout {
                let mut deferred = OofCandidates::new();
                if output
                    .oof_candidates
                    .as_slice()
                    .iter()
                    .any(|candidate| view.tree.node(candidate.node).is_top_layer)
                {
                    let all = output.oof_candidates.take();
                    for &candidate in all.as_slice() {
                        if view.tree.node(candidate.node).is_top_layer {
                            deferred.push(candidate);
                        } else {
                            output.oof_candidates.push(candidate);
                        }
                    }
                }
                compute_oof_layout(view, node_id, &mut output);
                if !deferred.is_empty() {
                    output.oof_candidates.append(&mut deferred);
                }
            }

            output
        });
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

impl<MeasureFunction> TraversePartialTree for LayoutTreeView<'_, MeasureFunction> {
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

impl<MeasureFunction> TraverseTree for LayoutTreeView<'_, MeasureFunction> {}

impl<MeasureFunction> LayoutPartialTree for LayoutTreeView<'_, MeasureFunction>
where
    MeasureFunction: FnMut(LayoutInput, taffy::NodeId, Option<&mut UiNodeData>, &taffy::Style) -> LayoutOutput,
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
    fn resolve_calc_value(&self, val: *const (), basis: f32) -> f32 {
        acacia_ui_style::resolve_taffy_ptr(val, basis)
    }

    #[inline]
    fn compute_child_layout(&mut self, node_id: taffy::NodeId, inputs: LayoutInput) -> LayoutOutput {
        self.compute_child_layout_inner(node_id, inputs, None)
    }
}

impl<MeasureFunction> LayoutContainingBlock for LayoutTreeView<'_, MeasureFunction>
where
    MeasureFunction: FnMut(LayoutInput, taffy::NodeId, Option<&mut UiNodeData>, &taffy::Style) -> LayoutOutput,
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

impl<MeasureFunction> CacheTree for LayoutTreeView<'_, MeasureFunction>
where
    MeasureFunction: FnMut(LayoutInput, taffy::NodeId, Option<&mut UiNodeData>, &taffy::Style) -> LayoutOutput,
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

impl<MeasureFunction> LayoutBlockContainer for LayoutTreeView<'_, MeasureFunction>
where
    MeasureFunction: FnMut(LayoutInput, taffy::NodeId, Option<&mut UiNodeData>, &taffy::Style) -> LayoutOutput,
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

impl<MeasureFunction> LayoutFlexboxContainer for LayoutTreeView<'_, MeasureFunction>
where
    MeasureFunction: FnMut(LayoutInput, taffy::NodeId, Option<&mut UiNodeData>, &taffy::Style) -> LayoutOutput,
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

impl<MeasureFunction> LayoutGridContainer for LayoutTreeView<'_, MeasureFunction>
where
    MeasureFunction: FnMut(LayoutInput, taffy::NodeId, Option<&mut UiNodeData>, &taffy::Style) -> LayoutOutput,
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
