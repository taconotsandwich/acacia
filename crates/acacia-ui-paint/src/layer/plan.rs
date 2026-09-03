//! Turning a frame's layer tree into the passes that resolve it.
//!
//! [`UiLayerTree`] says which subtrees are isolated and how large a surface
//! each one needs. What it does not say is where those surfaces come from, and
//! that is settled here: one plan per layer that gets a surface, worked out
//! once, and read again by everything that has to agree about it -- the buffer
//! the frame's view matrices are sized from, the passes the render graph is
//! given, and the composites those passes record.
//!
//! Not every layer gets one. A layer with nothing in it has no surface to size,
//! and a layer larger than a texture can be is one no device would allocate. A
//! layer without a plan is not dropped: its batches are drawn where they sit,
//! which is what would have happened had it never been isolated, so the only
//! thing lost is the effect.

use std::ops::Range;

use crate::batch::{UiCanvasDrawEntry, UiDrawList};
use crate::layer::{UiLayerComposite, UiLayerId, UiLayerStep, UiLayerTree};

/// The granularity a surface is allocated at.
///
/// A layer's bounds move by a pixel as it animates, and a surface sized to the
/// exact bounds would be a new texture on every one of those. Rounding up to a
/// block means a resizing layer asks the graph's pool for the same size until
/// it crosses a block boundary, at the cost of the margin between the two.
const SURFACE_BLOCK: u32 = 64;

/// The largest surface a layer is given.
///
/// This is the dimension every WebGPU device is required to support. A layer
/// that wants more than it is drawn in place instead, which loses the effect
/// and keeps the content, rather than asking for a texture that would fail to
/// allocate.
const MAX_SURFACE: u32 = 8192;

/// How many uniform slots one planned layer owns: the composite that puts it
/// back, and the two halves of the blur that may precede it.
///
/// They are counted per layer rather than per blurred layer so a slot is found
/// from the plan's own position, which every pass already knows.
pub const UNIFORMS_PER_LAYER: usize = 3;

/// The size a surface is allocated at to hold `width` by `height` pixels.
pub fn padded_surface_size(width: u32, height: u32) -> (u32, u32) {
    (padded_extent(width), padded_extent(height))
}

fn padded_extent(extent: u32) -> u32 {
    extent.max(1).div_ceil(SURFACE_BLOCK) * SURFACE_BLOCK
}

/// One isolated layer, sized and slotted, ready for a pass of its own.
#[derive(Debug, Clone, PartialEq)]
pub struct UiLayerPlan {
    pub layer: UiLayerId,
    /// What the layer composites back into. [`UiLayerId::ROOT`] is the canvas
    /// itself.
    pub parent: UiLayerId,
    /// Where the layer drew, in the space of whatever it sits in, already grown
    /// by how far its effect reads.
    pub bounds: [f32; 4],
    /// The corner of the surface the layer occupies, in pixels.
    pub content: (u32, u32),
    /// The surface itself, padded up to a block.
    pub surface: (u32, u32),
    /// The first view matrix slot the layer owns. The layer's own projection
    /// goes here, and the views its transformed batches name follow it.
    pub view_base: usize,
    pub view_count: usize,
    /// The layer's effect, folded into what the passes apply: a colour
    /// transform, an alpha multiplier, a blur and a mask.
    pub effect: UiLayerComposite,
}

impl UiLayerPlan {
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
            2.0 / width,
            0.0,
            0.0,
            0.0,
            0.0,
            -2.0 / height,
            0.0,
            0.0,
            0.0,
            0.0,
            1.0,
            0.0,
            -2.0 * self.bounds[0] / width - 1.0,
            2.0 * self.bounds[1] / height + 1.0,
            0.0,
            1.0,
        ]
    }

    /// The whole surface, as a scissor rectangle.
    pub fn surface_rect(&self) -> [u32; 4] {
        [0, 0, self.surface.0.max(1), self.surface.1.max(1)]
    }
}

/// Plan every isolated layer the canvases in `entries` draw.
///
/// Layers are visited in the order they were opened, so a layer is decided
/// after the one it sits in: a layer whose parent went unplanned goes unplanned
/// too, because there would be nothing to composite it into.
pub fn ui_layer_plans(
    draw_list: &UiDrawList,
    entries: &[UiCanvasDrawEntry],
    first_view_slot: usize,
) -> Vec<UiLayerPlan> {
    let layers = &draw_list.layers;
    let mut plans: Vec<UiLayerPlan> = Vec::new();
    let mut view_slot = first_view_slot;
    // `resolve_order` is deepest first; opened order is the reverse of it, and
    // that is the one where a parent is decided before its children.
    let opened: Vec<UiLayerId> = layers.resolve_order().collect();
    for layer in opened.into_iter().rev() {
        let parent = layers.parent(layer).unwrap_or(UiLayerId::ROOT);
        if parent != UiLayerId::ROOT && !plans.iter().any(|plan| plan.layer == parent) {
            continue;
        }
        let (Some(bounds), Some(content)) = (layers.bounds(layer), layers.surface_size(layer))
        else {
            continue;
        };
        let batches = layers.batches(layer);
        if batches.start >= batches.end {
            continue;
        }
        if parent == UiLayerId::ROOT && !canvas_holds(entries, &batches) {
            continue;
        }
        let surface = padded_surface_size(content.0, content.1);
        if surface.0 > MAX_SURFACE || surface.1 > MAX_SURFACE {
            continue;
        }
        let view_count = 1 + draw_list.batches[batches.start..batches.end]
            .iter()
            .map(|batch| batch.view_slot as usize)
            .max()
            .unwrap_or(0);
        plans.push(UiLayerPlan {
            layer,
            parent,
            bounds,
            content,
            surface,
            view_base: view_slot,
            view_count,
            effect: UiLayerComposite::of(layers.effect(layer)),
        });
        view_slot += view_count;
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
) -> Vec<UiLayerStep> {
    expand(layers, plans, layers.canvas_steps(span))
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
    if let Some(UiLayerStep::Batches(last)) = steps.last_mut() {
        if last.end == range.start {
            last.end = range.end;
            return;
        }
    }
    steps.push(UiLayerStep::Batches(range));
}

/// Whether one of the canvases in `entries` holds `batches`.
///
/// A layer belongs to exactly one canvas, and a canvas that is not in this
/// feature's list is drawn by another one. Planning a layer that no canvas here
/// holds would write a surface nothing in this graph reads.
fn canvas_holds(entries: &[UiCanvasDrawEntry], batches: &Range<usize>) -> bool {
    entries.iter().any(|entry| {
        let start = entry.batch_start;
        let end = start.saturating_add(entry.batch_count);
        batches.start >= start && batches.end <= end
    })
}

#[cfg(test)]
#[path = "../tests/layer/plan/mod.rs"]
mod tests;
