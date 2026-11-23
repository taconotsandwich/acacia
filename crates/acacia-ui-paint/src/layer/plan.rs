//! Turning a frame's layer tree into the passes that resolve it.
//!
//! [`UiLayerTree`] says which subtrees are isolated and how large a surface
//! each one needs. What it does not say is where those surfaces come from, and
//! that is settled here: one plan per layer that gets a surface, worked out
//! once, and read again by everything that has to agree about it -- the buffer
//! the frame's view matrices are sized from, the passes the render graph is
//! given, and the composites those passes record.
//!
//! Surfaces cover the visible sampling region, in the pixels of whatever they
//! composite back into. Oversized regions retain their effects at a reduced
//! raster scale within the device's texture limit.

use std::ops::Range;

use crate::UiPixelGrid;
use crate::batch::{UiCanvasDrawEntry, UiDrawEntryId, UiDrawList};
use crate::layer::{UiEffect, UiEffectPass, UiLayerComposite, UiLayerId, UiLayerStep, UiLayerTree};

/// The granularity a surface is allocated at.
///
/// A layer's bounds move by a pixel as it animates, and a surface sized to the
/// exact bounds would be a new texture on every one of those. Rounding up to a
/// block means a resizing layer asks the graph's pool for the same size until
/// it crosses a block boundary, at the cost of the margin between the two.
const SURFACE_BLOCK: u32 = 64;

/// The size a surface is allocated at to hold `width` by `height` pixels.
pub fn padded_surface_size(width: u32, height: u32) -> (u32, u32) {
    (padded_extent(width), padded_extent(height))
}

fn padded_extent(extent: u32) -> u32 {
    extent
        .max(1)
        .checked_add(SURFACE_BLOCK - 1)
        .map(|extent| extent / SURFACE_BLOCK * SURFACE_BLOCK)
        .unwrap_or(u32::MAX)
}

/// One isolated layer, sized and slotted, ready for a pass of its own.
#[derive(Debug, Clone, PartialEq)]
pub struct UiLayerPlan {
    pub layer: UiLayerId,
    pub canvas: UiDrawEntryId,
    /// What the layer composites back into. [`UiLayerId::ROOT`] is the canvas
    /// itself.
    pub parent: UiLayerId,
    pub boundary_clip: crate::ClipId,
    /// Where the layer drew, in the space of whatever it sits in, already grown
    /// by how far its effect reads.
    pub bounds: [f32; 4],
    pub mask_bounds: [f32; 4],
    /// Raster pixels per canvas unit; large surfaces are sampled at this scale.
    pub raster_scale: [f32; 2],
    /// The corner of the surface the layer occupies, in pixels.
    pub content: (u32, u32),
    /// The surface itself, padded up to a block.
    pub surface: (u32, u32),
    /// The first view matrix slot the layer owns. The layer's own projection
    /// goes here, and the views its transformed batches name follow it.
    pub view_base: usize,
    pub view_count: usize,
    /// The first uniform slot; ordered passes occupy the following slots.
    pub uniform_base: usize,
    /// The passes the layer's effect chain runs over its surface, in order.
    pub passes: Vec<UiEffectPass>,
    /// Whether the surface starts from the parent's paint preceding the layer
    /// rather than from the layer's own batches.
    pub backdrop: bool,
    /// The final composite, after the ordered passes.
    pub composite: UiLayerComposite,
}

impl UiLayerPlan {
    /// Whether a pass draws what lies behind the layer: the layer's own, when
    /// its surface starts from its backdrop, or the copy a blend that reads the
    /// backdrop composites against. Either takes one more uniform slot, for
    /// the capture of what the target held before the canvas drew.
    pub fn draws_behind(&self) -> bool {
        self.backdrop || self.composite.blend.reads_backdrop()
    }

    pub fn uniform_count(&self) -> usize {
        self.passes.len() + 1 + usize::from(self.draws_behind())
    }

    /// The projection the layer's batches are drawn through.
    ///
    /// Batches keep the canvas-space positions they were built with, so the
    /// layer's own origin is subtracted here rather than baked into the
    /// instances: the same batch draws identically whether it ends up in a
    /// surface or on the target.
    pub fn view_matrix(&self) -> [f32; 16] {
        let width = self.surface.0.max(1) as f32;
        let height = self.surface.1.max(1) as f32;
        [
            2.0 * self.raster_scale[0] / width,
            0.0,
            0.0,
            0.0,
            0.0,
            -2.0 * self.raster_scale[1] / height,
            0.0,
            0.0,
            0.0,
            0.0,
            1.0,
            0.0,
            -2.0 * (self.bounds[0] * self.raster_scale[0]) / width - 1.0,
            2.0 * (self.bounds[1] * self.raster_scale[1]) / height + 1.0,
            0.0,
            1.0,
        ]
    }

    /// The surface's own pixels, from the layer's corner: the grid a layer
    /// nested in this one composites onto.
    pub fn surface_grid(&self) -> UiPixelGrid {
        let [sx, sy] = self.raster_scale;
        UiPixelGrid {
            scale: self.raster_scale,
            offset: [-self.bounds[0] * sx, -self.bounds[1] * sy],
        }
    }

    /// The whole surface, as a scissor rectangle.
    pub fn surface_rect(&self) -> [u32; 4] {
        [0, 0, self.surface.0.max(1), self.surface.1.max(1)]
    }
}

/// Plan every isolated layer the canvases in `canvases` draw.
///
/// Each canvas comes with the grid of the pixels it is drawn onto, and a
/// layer is drawn at that grid's scale: a canvas on a window at twice the
/// scale has its layers drawn at twice as many pixels as layout pixels. A
/// layer inside another is drawn on the grid of the surface it sits in.
///
/// Layers are visited in the order they were opened, so a layer is decided
/// after the one it sits in: a layer whose parent went unplanned goes unplanned
/// too, because there would be nothing to composite it into.
pub fn ui_layer_plans(
    draw_list: &UiDrawList,
    canvases: &[(UiCanvasDrawEntry, UiPixelGrid)],
    first_view_slot: usize,
    max_texture_dimension_2d: u32,
) -> Vec<UiLayerPlan> {
    let layers = &draw_list.layers;
    let mut plans: Vec<UiLayerPlan> = Vec::new();
    let mut view_slot = first_view_slot;
    let mut uniform_slot = 0;
    // `resolve_order` is deepest first; opened order is the reverse of it, and
    // that is the one where a parent is decided before its children.
    let opened: Vec<UiLayerId> = layers.resolve_order().collect();
    for layer in opened.into_iter().rev() {
        let parent = layers.parent(layer).unwrap_or(UiLayerId::ROOT);
        if parent != UiLayerId::ROOT && !plans.iter().any(|plan| plan.layer == parent) {
            continue;
        }
        let Some(bounds) = layers.bounds(layer) else {
            continue;
        };
        let batches = layers.batches(layer);
        let chain = layers.chain(layer);
        let backdrop = matches!(chain.first(), Some(UiEffect::Backdrop));
        let Some((canvas, canvas_grid)) = canvases.iter().find(|(entry, _)| {
            layers
                .canvas(layer)
                .is_none_or(|canvas| canvas == entry.id())
                && batches.start >= entry.batch_start
                && batches.end <= entry.batch_start.saturating_add(entry.batch_count)
        }) else {
            continue;
        };
        let parent_plan = plans.iter().find(|plan| plan.layer == parent);
        let grid = parent_plan.map_or(*canvas_grid, UiLayerPlan::surface_grid);
        let clip_stop = parent_plan.map_or(crate::ClipId::ROOT, |plan| plan.boundary_clip);
        let clip = draw_list
            .clips
            .rect_since(layers.boundary_clip(layer), clip_stop);
        let Some(fit) = super::surface::fit(
            bounds,
            super::surface::visible_region(parent_plan, canvas),
            clip,
            layers.reach(layer),
            grid,
            max_texture_dimension_2d,
        ) else {
            continue;
        };
        let (passes, composite) = UiEffectPass::ordered(chain);
        // The views of every batch a pass of this layer draws: what lies
        // behind it as well as its own, when anything draws what lies behind.
        let source_batches = if backdrop {
            canvas.batch_start..batches.start
        } else if composite.blend.reads_backdrop() {
            canvas.batch_start..batches.end
        } else {
            batches.clone()
        };
        let view_count = 1 + draw_list.batches[source_batches]
            .iter()
            .map(|batch| batch.view_slot as usize)
            .max()
            .unwrap_or(0);
        let plan = UiLayerPlan {
            layer,
            canvas: canvas.id(),
            parent,
            boundary_clip: layers.boundary_clip(layer),
            bounds: fit.bounds,
            mask_bounds: bounds,
            raster_scale: fit.scale,
            content: fit.content,
            surface: fit.surface,
            view_base: view_slot,
            view_count,
            uniform_base: uniform_slot,
            passes,
            backdrop,
            composite,
        };
        view_slot += plan.view_count;
        uniform_slot += plan.uniform_count();
        plans.push(plan);
    }
    plans
}

/// One past the last view matrix slot `plans` reach.
pub fn ui_layer_view_end(plans: &[UiLayerPlan], first_view_slot: usize) -> usize {
    plans
        .iter()
        .map(|plan| plan.view_base + plan.view_count)
        .max()
        .unwrap_or(first_view_slot)
}

/// The plan for `layer`, if it has one.
pub fn ui_layer_plan(plans: &[UiLayerPlan], layer: UiLayerId) -> Option<(usize, &UiLayerPlan)> {
    plans
        .iter()
        .enumerate()
        .find(|(_, plan)| plan.layer == layer)
}

/// How a canvas's own span of batches is drawn: its batches in order, with a
/// planned layer composited where its batches sat.
pub fn ui_canvas_steps(
    layers: &UiLayerTree,
    plans: &[UiLayerPlan],
    span: Range<usize>,
    canvas: UiDrawEntryId,
) -> Vec<UiLayerStep> {
    let steps = layers
        .canvas_steps(span)
        .into_iter()
        .filter(|step| match step {
            UiLayerStep::Batches(_) => true,
            UiLayerStep::Composite(layer) => {
                layers.canvas(*layer).is_none_or(|owner| owner == canvas)
            }
        })
        .collect();
    expand(layers, plans, steps)
}

/// The same, for what one planned layer holds.
pub fn ui_layer_steps(
    layers: &UiLayerTree,
    plans: &[UiLayerPlan],
    layer: UiLayerId,
) -> Vec<UiLayerStep> {
    expand(layers, plans, layers.steps(layer))
}

/// Replace the composite of every unplanned layer with what that layer holds,
/// so a layer that went unplanned is drawn in place instead of being skipped.
fn expand(
    layers: &UiLayerTree,
    plans: &[UiLayerPlan],
    steps: Vec<UiLayerStep>,
) -> Vec<UiLayerStep> {
    let mut out: Vec<UiLayerStep> = Vec::with_capacity(steps.len());
    for step in steps {
        match step {
            UiLayerStep::Batches(range) => push_batches(&mut out, range),
            UiLayerStep::Composite(child) if plans.iter().any(|plan| plan.layer == child) => {
                out.push(UiLayerStep::Composite(child));
            }
            UiLayerStep::Composite(child) => {
                for inner in expand(layers, plans, layers.steps(child)) {
                    match inner {
                        UiLayerStep::Batches(range) => push_batches(&mut out, range),
                        composite => out.push(composite),
                    }
                }
            }
        }
    }
    out
}

/// Append a batch range, joining it to the one before it when they meet, so
/// expanding a layer away leaves the run of batches it was cut out of whole.
fn push_batches(steps: &mut Vec<UiLayerStep>, range: Range<usize>) {
    if range.start >= range.end {
        return;
    }
    if let Some(UiLayerStep::Batches(last)) = steps.last_mut()
        && last.end == range.start
    {
        last.end = range.end;
        return;
    }
    steps.push(UiLayerStep::Batches(range));
}

#[cfg(test)]
#[path = "../tests/layer/plan/mod.rs"]
mod tests;
