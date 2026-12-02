use taffy::prelude::*;
use taffy::{
    BlockContext, CacheTree, DetailedGridInfo, DetailedLayoutInfo, LayoutBlockContainer, LayoutContainingBlock,
    LayoutFlexboxContainer, LayoutGridContainer, LayoutInput, LayoutOutput, LayoutPartialTree, RunMode,
    TraversePartialTree, TraverseTree, compute_block_layout, compute_cached_layout, compute_flexbox_layout,
    compute_grid_layout, compute_hidden_layout, compute_oof_layout,
};

use super::{LayoutTree, UiNodeData};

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
            let node = self.tree.node_mut(node_id);
            node.final_layout = Layout::with_order(0);
            node.data.resolved_baseline = None;
            return compute_hidden_layout(self, node_id);
        }

        let output = compute_cached_layout(self, node_id, inputs, |view, node_id, inputs| {
            let display_mode = view.tree.node(node_id).style.display;
            let has_children = view.child_count(node_id) > 0;

            let mut output = match (display_mode, has_children) {
                (taffy::Display::None, _) => compute_hidden_layout(view, node_id),
                (taffy::Display::Block, true) => compute_block_layout(view, node_id, inputs, block_ctx),
                (taffy::Display::FlowRoot, true) => compute_block_layout(view, node_id, inputs, None),
                (taffy::Display::Flex, true) => compute_flexbox_layout(view, node_id, inputs),
                (taffy::Display::Grid, true) => compute_grid_layout(view, node_id, inputs),
                (_, false) => {
                    let node = view.tree.node_mut(node_id);
                    (view.measure_function)(inputs, node_id, Some(&mut node.data), &node.style)
                }
            };

            if has_children && let Some(baseline) = view.tree.node(node_id).data.explicit_baseline {
                output.baselines = taffy::Baselines::from_first(Some(baseline));
            }

            if inputs.run_mode == RunMode::PerformLayout {
                compute_oof_layout(view, node_id, &mut output);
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
        = &'a taffy::Style
    where
        Self: 'a;

    type CustomIdent = String;

    #[inline]
    fn get_core_container_style(&self, node_id: taffy::NodeId) -> Self::CoreContainerStyle<'_> {
        &self.tree.node(node_id).style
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
        self.get_core_container_style(node_id)
    }

    #[inline]
    fn get_block_child_style(&self, child_node_id: taffy::NodeId) -> Self::BlockItemStyle<'_> {
        self.get_core_container_style(child_node_id)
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
        = &'a taffy::Style
    where
        Self: 'a;
    type GridItemStyle<'a>
        = &'a taffy::Style
    where
        Self: 'a;

    #[inline]
    fn get_grid_container_style(&self, node_id: taffy::NodeId) -> Self::GridContainerStyle<'_> {
        &self.tree.node(node_id).style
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
