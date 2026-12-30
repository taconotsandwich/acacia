//! Getting a frame's UI onto the device.
//!
//! Paint produces a draw list of batches naming image sources; this is where
//! those sources become textures, the instances become bytes, and both reach
//! the GPU. It owns the pipeline the UI draws with, the catalog images it
//! samples, and the handover a package's own frames come through, so nothing
//! upstream of paint has to name a device at all.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use acacia_ecs::{Resource, World};
use acacia_loader::AssetServer;
use acacia_text::GlyphAtlas;

use crate::UIPixelGrid;
use crate::batch::{BatchKind, UICanvasDrawEntry, UIDrawList};
use crate::batch::{UIOverlayDrawList, UIScreenCameraDrawList, UIWorldSpaceDrawList};
use crate::dynamic_source::{UIDynamicFramePumps, UIDynamicFrameSink, UIDynamicImageSources};
use crate::gpu_buffers::UIGpuBuffers;
use crate::instance::{
    UIGradientGpuInstance, UIGradientStopGpu, UIImageGpuInstance, UIImageSource, UIRectGpuInstance,
    UIShadowGpuInstance, UITextGpuInstance,
};
use crate::layer::{UIEffect, UIEffectPass, UIMaskSource, ui_layer_view_end};
use crate::pipeline::{UIPipelineRes, UIPipelines};

mod assets;
mod background;
mod fit;
mod gradients;
mod instances;
mod pixels;
pub mod resolvers;
mod text;

use assets::{WrongTypeUIImageWarnings, resolve_dynamic_ui_images_into, resolve_referenced_ui_images_into};
pub(crate) use background::resolved_background_tiles;
use gradients::gradient_gpu_instances_into;
use instances::resolved_ui_image_instances_into;
use pixels::{batch_pixel_grids_into, canvas_grid};
use resolvers::{ResolvedUIImage, UIImageResolvers};

/// Register the loader that turns a catalog image into the pixels the UI
/// samples. Paint owns UI image residency, so it owns the decode step too.
pub fn register_ui_image_loader(server: &mut AssetServer) {
    server.register_loader(acacia_image::ImageLoader);
}

#[derive(Default)]
struct UIGpuUploadScratch {
    image_sources: Vec<UIImageSource>,
    image_source_seen: HashSet<UIImageSource>,
    resolved_images: HashMap<UIImageSource, ResolvedUIImage>,
    sample_transforms: HashMap<UIImageSource, [f32; 6]>,
    pixel_grids: Vec<UIPixelGrid>,
    screen_view_matrices: Vec<(usize, [f32; 2])>,
    resolved_image_instances: Vec<UIImageGpuInstance>,
    resolved_text_instances: Vec<UITextGpuInstance>,
    resolved_rect_instances: Vec<UIRectGpuInstance>,
    resolved_shadow_instances: Vec<UIShadowGpuInstance>,
    gradient_instances: Vec<UIGradientGpuInstance>,
    gradient_stops: Vec<UIGradientStopGpu>,
    wrong_type_warnings: WrongTypeUIImageWarnings,
}

impl Resource for UIGpuUploadScratch {}

struct UIImageUploadInput<'a> {
    world: &'a World,
    asset_server: Option<&'a AssetServer>,
    gpu: &'a acacia_gpu::GpuDevice,
    pipeline_res: &'a UIPipelineRes,
    image_sources: &'a [UIImageSource],
    image_resolvers: Option<&'a UIImageResolvers>,
    /// Where the alpha of the images some element hit-tests with is kept.
    coverage: Option<&'a mut crate::UIImageCoverage>,
}

// ---------------------------------------------------------------------------
// GPU upload: push draw list + glyph atlas to GPU
// ---------------------------------------------------------------------------

/// The ids of the features that draw UI with [`UIPipelines`].
const UI_FEATURE_IDS: [&str; 4] = [
    "acacia::ui_overlay",
    "acacia::ui_world_space",
    "acacia::ui_screen_camera",
    "acacia::sprites",
];

/// The color formats the UI features of every pipeline the frame may draw
/// with write into: the live pipeline and each camera renderer. The frame
/// target's is left out while there is none to name it, and `None` when it
/// was the only one.
fn ui_pipeline_target_formats(
    world: &World,
    ldr_format: acacia_rhi::TextureFormat,
) -> Option<Vec<acacia_rhi::TextureFormat>> {
    let live = world.get_resource::<acacia_render::AcaciaRenderer>();
    let renderers = world.get_resource::<acacia_render::CameraRenderers>();
    let pipelines = live.as_deref().into_iter().chain(
        renderers
            .as_deref()
            .into_iter()
            .flat_map(|renderers| renderers.renderers()),
    );
    let has_frame_target = world.get_resource::<acacia_render::FrameTarget>().is_some();
    let mut formats = Vec::new();
    let mut unnamed = false;
    for feature in pipelines.flat_map(|pipeline| pipeline.feature_info()) {
        if !UI_FEATURE_IDS.contains(&feature.id) {
            continue;
        }
        let slots = if feature.id == "acacia::sprites" {
            &feature.produces[..feature.produces.len().min(1)]
        } else {
            &feature.produces[..]
        };
        for slot in slots {
            let acacia_render::PipelineSlot::Color(target) = slot else {
                continue;
            };
            if target == acacia_render::FRAME_TARGET_GRAPH_OUTPUT && !has_frame_target {
                unnamed = true;
                continue;
            }
            let format = crate::feature::ui_target_format(world, target);
            if !formats.contains(&format) {
                formats.push(format);
            }
        }
    }
    if formats.is_empty() {
        if unnamed {
            return None;
        }
        formats.push(ldr_format);
    }
    Some(formats)
}

pub fn ui_gpu_upload_system(world: &mut World) {
    acacia_render::prepare_filter_gpu(world);
    let target_settings = world
        .get_resource::<acacia_render::RenderTargetSettings>()
        .map(|settings| *settings)
        .unwrap_or_default();
    let Some(target_formats) = ui_pipeline_target_formats(world, target_settings.ldr_format) else {
        return;
    };
    let depth_format = target_settings.depth_format;
    let needs_pipeline = world
        .get_resource::<UIPipelines>()
        .is_none_or(|pipelines| !pipelines.draw_into(&target_formats, depth_format));

    if needs_pipeline {
        let pipeline_result = {
            let Some(gpu) = world.get_resource::<acacia_gpu::GpuDevice>() else {
                return;
            };
            let Some(shaders) = world
                .get_resource::<acacia_shader::ShaderVariantCache>()
                .map(|cache| Arc::clone(cache.library()))
            else {
                return;
            };
            // Finish cold resource preparation before this output's first frame.
            gpu.pipeline_cache()
                .warmup(|| UIPipelines::new(&gpu, &shaders, &target_formats, depth_format))
        };
        match pipeline_result {
            Ok(pipelines) => world.insert_resource(pipelines),
            Err(error) => {
                tracing::error!(%error, "failed to initialize UI pipeline");
                return;
            }
        }
    }

    if !world.resources().contains::<UIGpuUploadScratch>() {
        world.insert_resource(UIGpuUploadScratch::default());
    }

    if !world.resources().contains::<crate::UIImageMetrics>() {
        world.insert_resource(crate::UIImageMetrics::default());
    }
    if !world.resources().contains::<crate::UIMaterialGpuCache>() {
        world.insert_resource(crate::UIMaterialGpuCache::default());
    }
    // The layer plan is worked out here and again when the render graph is
    // built, from the same draw list, so the slots a layer is given and the
    // buffer they are written into are sized from one calculation.
    let layer_plans = ui_frame_layer_plans(world);
    let view_matrix_count = ui_layer_view_end(&layer_plans, ui_canvas_view_matrix_count(world));
    let composite_count = layer_plans.iter().map(|plan| plan.uniform_count()).sum();

    let world: &World = world;
    let resources = world.resources();
    let Some(draw_list) = resources.borrow::<UIDrawList>() else {
        return;
    };
    let Some(gpu) = resources.borrow::<acacia_gpu::GpuDevice>() else {
        return;
    };
    let asset_server = resources.borrow::<AssetServer>();
    if let Some(material_cache) = resources.borrow::<crate::UIMaterialGpuCache>() {
        let shader_cache = resources.borrow::<acacia_shader::ShaderVariantCache>();
        crate::material::prepare_ui_materials(
            &material_cache,
            &gpu,
            asset_server.as_deref(),
            shader_cache.as_deref(),
            &layer_plans,
        );
    }
    if draw_list.batches.is_empty() && layer_plans.is_empty() {
        resources.borrow_mut::<crate::UIImageMetrics>().unwrap().clear();
        resources
            .borrow_mut::<UIGpuUploadScratch>()
            .expect("inserted above")
            .wrong_type_warnings
            .clear();
        return;
    }
    let image_resolvers = resources.borrow::<UIImageResolvers>();
    let mut coverage = resources.borrow_mut::<crate::UIImageCoverage>();
    let Some(pipelines) = resources.borrow::<UIPipelines>() else {
        return;
    };
    let Some(mut atlas) = resources.borrow_mut::<GlyphAtlas>() else {
        return;
    };
    let mut upload_scratch = resources.borrow_mut::<UIGpuUploadScratch>().expect("inserted above");
    let upload_scratch = &mut *upload_scratch;
    ui_image_sources_into(
        &draw_list,
        &mut upload_scratch.image_sources,
        &mut upload_scratch.image_source_seen,
    );
    ui_screen_view_matrices_into(world, &mut upload_scratch.screen_view_matrices);

    let dynamic_sources = resources.borrow::<UIDynamicImageSources>();
    let frame_pumps = resources.borrow::<UIDynamicFramePumps>();
    let Some(mut gpu_buffers) = resources.borrow_mut::<UIGpuBuffers>() else {
        return;
    };
    let draw_list = &*draw_list;
    let gpu = &gpu;
    let pipeline_res = pipelines.bindings();
    let atlas = &mut *atlas;
    let gpu_buffers = &mut *gpu_buffers;
    // First, so a texture source whose element unmounted still hands its last
    // frame back to the producer.
    if let Err(error) = gpu_buffers.report_sampled_textures(gpu) {
        tracing::warn!(%error, "failed to report sampled UI textures");
    }
    // An element that unmounted took its source out of the registry; this is
    // where its texture and bind group go with it.
    if let Some(dynamic_sources) = dynamic_sources.as_deref() {
        gpu_buffers.retain_dynamic_sources(dynamic_sources);
    }

    let upload_result = (|| -> Result<(), acacia_gpu::GpuError> {
        gpu_buffers.begin_frame(gpu)?;
        gpu_buffers.rebind_for_pipeline(gpu, pipeline_res)?;
        // Packages offer their own frames here, after the pipeline exists and
        // after retired sources lost their textures, so a frame never lands in
        // a bind group belonging to a dead layout or a dead element.
        if let (Some(dynamic_sources), Some(frame_pumps)) = (dynamic_sources.as_deref(), frame_pumps.as_deref()) {
            let mut sink = UIDynamicFrameSink::new(gpu, pipeline_res, dynamic_sources, gpu_buffers);
            for pump in frame_pumps.pumps() {
                pump(world, &mut sink);
            }
        }
        gpu_buffers.ensure_buffers(
            gpu,
            view_matrix_count,
            composite_count,
            &draw_list.clips,
            draw_list.rect_instances.len(),
            draw_list.text_instances.len(),
            draw_list.shadow_instances.len(),
            draw_list.image_instances.len(),
            draw_list.gradient_instances.len(),
            pipeline_res,
        )?;
        let mask_ranges = collect_gradient_stops_into(
            &draw_list.gradient_stops,
            &layer_plans,
            &mut upload_scratch.gradient_stops,
        );
        gpu_buffers.set_mask_stop_ranges(mask_ranges);
        gpu_buffers.ensure_gradient_stops(gpu, upload_scratch.gradient_stops.len(), pipeline_res)?;
        gpu_buffers.ensure_atlas(gpu, atlas.width(), atlas.height(), pipeline_res)?;
        resolve_referenced_ui_images_into(
            gpu_buffers,
            UIImageUploadInput {
                world,
                asset_server: asset_server.as_deref(),
                gpu,
                pipeline_res,
                image_sources: &upload_scratch.image_sources,
                image_resolvers: image_resolvers.as_deref(),
                coverage: coverage.as_deref_mut(),
            },
            &mut upload_scratch.resolved_images,
            &mut upload_scratch.wrong_type_warnings,
        );
        // After the pumps, so a source that produced a frame this frame is
        // measured at the size it just produced rather than the previous one.
        resolve_dynamic_ui_images_into(
            gpu_buffers,
            &upload_scratch.image_sources,
            &mut upload_scratch.resolved_images,
            &mut upload_scratch.sample_transforms,
        );
        batch_pixel_grids_into(world, draw_list, &layer_plans, &mut upload_scratch.pixel_grids);
        resources
            .borrow_mut::<crate::UIImageMetrics>()
            .unwrap()
            .replace_resolved(&upload_scratch.resolved_images);
        resolved_ui_image_instances_into(
            draw_list,
            &upload_scratch.resolved_images,
            &upload_scratch.sample_transforms,
            &upload_scratch.pixel_grids,
            &mut upload_scratch.resolved_image_instances,
        );
        pixels::place_text_grids(world, &mut upload_scratch.pixel_grids);
        text::resolve_text_instances_into(world, draw_list, upload_scratch);
        let image_instances = &upload_scratch.resolved_image_instances;
        for (view_index, [width, height]) in &upload_scratch.screen_view_matrices {
            gpu_buffers.upload_orthographic_view_matrix_at(gpu, *view_index, *width, *height)?;
        }
        gpu_buffers.upload_shadow_instances(gpu, &upload_scratch.resolved_shadow_instances)?;
        gpu_buffers.upload_rect_instances(gpu, &upload_scratch.resolved_rect_instances)?;
        gpu_buffers.upload_draw_list_paths(
            gpu,
            pipeline_res,
            &draw_list.path_vertices,
            &draw_list.linear_path_vertices,
        )?;
        gpu_buffers.upload_text_instances(gpu, &upload_scratch.resolved_text_instances)?;
        gpu_buffers.upload_image_instances(gpu, image_instances)?;
        gradient_gpu_instances_into(&draw_list.gradient_instances, &mut upload_scratch.gradient_instances);
        gradients::snap_gradient_quads(
            world,
            draw_list,
            &upload_scratch.pixel_grids,
            &mut upload_scratch.gradient_instances,
        );
        gpu_buffers.upload_gradient_instances(gpu, &upload_scratch.gradient_instances)?;
        gpu_buffers.upload_gradient_stops(gpu, &upload_scratch.gradient_stops)?;
        gpu_buffers.upload_clip_masks(gpu, &draw_list.clips)?;

        if atlas.is_dirty() {
            gpu_buffers.upload_atlas(gpu, atlas.data(), atlas.width(), atlas.height())?;
            atlas.clear_dirty();
        }
        Ok(())
    })();
    if let Err(error) = upload_result {
        tracing::warn!(%error, "failed to upload UI GPU data");
    }
}

/// Every image source the draw list references, once each.
///
/// Both kinds are collected, because both have to be resolved before the
/// instances are built: a catalog key is asked of the asset server, while a
/// dynamic source is measured from the texture its owner's frames land in. The
/// two are told apart by the resolvers that read this list, not here.
///
/// A batch is not the only thing that names an image. A layer effect names one
/// too -- a mask is an image the compositor reads rather than one a quad draws
/// -- and it is gathered here beside them, so a mask arrives resolved by the
/// same asset server and measured by the same code as any other image, and a
/// dynamic source used as a mask needs no path of its own.
fn ui_image_sources_into(draw_list: &UIDrawList, sources: &mut Vec<UIImageSource>, seen: &mut HashSet<UIImageSource>) {
    sources.clear();
    seen.clear();
    for batch in &draw_list.batches {
        if batch.kind != BatchKind::Image || batch.instance_count == 0 {
            continue;
        }
        let Some(source) = batch.image_source.as_ref() else {
            continue;
        };
        if seen.insert(source.clone()) {
            sources.push(source.clone());
        }
    }
    let chains = draw_list.layers.chains();
    for source in chains.flat_map(|(_, chain)| chain.iter().filter_map(UIEffect::image_source)) {
        if seen.insert(source.clone()) {
            sources.push(source.clone());
        }
    }
    seen.clear();
}

/// The view matrix slots the frame's canvases name, before any isolated layer
/// asks for one of its own.
pub(crate) fn ui_canvas_view_matrix_count(world: &World) -> usize {
    let mut count = 1u32;
    if let Some(list) = world.get_resource::<UIOverlayDrawList>() {
        count = count.max(view_matrix_end(&list.entries));
    }
    if let Some(list) = world.get_resource::<UIScreenCameraDrawList>() {
        count = count.max(view_matrix_end(&list.entries));
    }
    if let Some(list) = world.get_resource::<UIWorldSpaceDrawList>() {
        count = count.max(view_matrix_end(&list.entries));
    }
    count as usize
}

/// Every isolated layer in the frame, across all canvas modes.
///
/// This is the one place the plan is made. The upload system sizes buffers from
/// it and the render graph builds passes from it, and both call this rather
/// than deciding for themselves which layers are isolated.
pub(crate) fn ui_frame_layer_plans(world: &World) -> Vec<crate::layer::UILayerPlan> {
    let first_view_slot = ui_canvas_view_matrix_count(world);
    let Some(draw_list) = world.get_resource::<UIDrawList>() else {
        return Vec::new();
    };
    // A screen canvas is drawn onto its window or its rectangle, and its
    // layers onto the same pixels. An axis-aligned world canvas has the
    // camera's projected grid; other world planes retain canvas units.
    let on_screen = |entry: &UICanvasDrawEntry| {
        let grid = canvas_grid(world, entry).unwrap_or(UIPixelGrid::CANVAS);
        (entry.clone(), grid)
    };
    let mut canvases = Vec::new();
    if let Some(list) = world.get_resource::<UIOverlayDrawList>() {
        canvases.extend(list.entries.iter().map(on_screen));
    }
    if let Some(list) = world.get_resource::<UIScreenCameraDrawList>() {
        canvases.extend(list.entries.iter().map(on_screen));
    }
    if let Some(list) = world.get_resource::<UIWorldSpaceDrawList>() {
        let in_world = |entry: &UICanvasDrawEntry| {
            (
                entry.clone(),
                crate::renderer::world_ui_pixel_grid(world, entry).unwrap_or(UIPixelGrid::CANVAS),
            )
        };
        canvases.extend(list.entries.iter().map(in_world));
    }
    let limit = world
        .get_resource::<acacia_gpu::GpuDevice>()
        .map_or(u32::MAX, |gpu| gpu.limits().max_texture_dimension_2d);
    crate::layer::ui_layer_plans(&draw_list, &canvases, first_view_slot, limit)
}

/// One past the last view matrix any of `entries` owns.
///
/// A canvas owns a block rather than a single matrix: one view of its own, and
/// one more for each transform its batches are drawn through.
fn view_matrix_end(entries: &[UICanvasDrawEntry]) -> u32 {
    entries
        .iter()
        .map(|entry| entry.view_index.saturating_add(entry.view_count.max(1)))
        .max()
        .unwrap_or(1)
}

/// The orthographic view each screen-space canvas is drawn through, by index.
///
/// A canvas is measured against its own window -- or against the camera
/// viewport or preview rect standing in for one -- and drawn through a view of
/// exactly that size, so two windows of different sizes project their canvases
/// through different matrices without either knowing the other exists.
fn ui_screen_view_matrices_into(world: &World, matrices: &mut Vec<(usize, [f32; 2])>) {
    matrices.clear();
    if let Some(list) = world.get_resource::<UIOverlayDrawList>() {
        push_screen_view_matrices(matrices, &list.entries);
    }
    if let Some(list) = world.get_resource::<UIScreenCameraDrawList>() {
        push_screen_view_matrices(matrices, &list.entries);
    }
}

fn collect_gradient_stops_into(
    draw_stops: &[UIGradientStopGpu],
    plans: &[crate::layer::UILayerPlan],
    out: &mut Vec<UIGradientStopGpu>,
) -> HashMap<Box<[u8]>, (u32, u32)> {
    out.clear();
    out.extend_from_slice(draw_stops);
    let mut ranges = HashMap::new();
    let mut record = |mask: &Option<(UIMaskSource, crate::UIMaskMode)>| {
        let Some((UIMaskSource::Gradient(grad_mask), _)) = mask else {
            return;
        };
        let key = grad_mask.gradient.stops_key();
        if ranges.contains_key(&key) {
            return;
        }
        let start = out.len() as u32;
        let stops = grad_mask.gradient.stops();
        out.extend(stops.iter().copied().map(UIGradientStopGpu::from));
        ranges.insert(key, (start, stops.len() as u32));
    };
    for plan in plans {
        record(&plan.composite.mask);
        for pass in &plan.passes {
            if let UIEffectPass::Color(step) = pass {
                record(&step.mask);
            }
        }
    }
    ranges
}

fn push_screen_view_matrices(matrices: &mut Vec<(usize, [f32; 2])>, entries: &[UICanvasDrawEntry]) {
    for entry in entries {
        matrices.push((entry.view_index as usize, entry.layout_size));
    }
}

#[cfg(test)]
#[path = "tests/upload/mod.rs"]
mod tests;
