use std::collections::{HashMap, HashSet};

use acacia_ecs::{Resource, World};
use acacia_image::Image;
use acacia_loader::AssetServer;
use acacia_ui_paint::{
    BatchKind, UiCanvasDrawEntry, UiDrawList, UiGpuBuffers, UiOverlayDrawList, UiPipelineRes,
    UiScreenCameraDrawList, UiTextInstance, UiWorldSpaceDrawList,
};
use acacia_ui_text::GlyphAtlas;
use acacia_window::PRIMARY_WINDOW_ID;

use crate::integration::{ResolvedUiImage, UiImageResolveContext, UiImageResolvers};

use super::ui_frame_context_ptr;

#[derive(Default)]
struct UiGpuUploadScratch {
    image_keys: Vec<String>,
    image_key_seen: HashSet<String>,
    resolved_image_uvs: HashMap<String, ResolvedUiImage>,
    screen_view_matrices: Vec<(usize, [f32; 2])>,
    resolved_image_instances: Vec<UiTextInstance>,
}

impl Resource for UiGpuUploadScratch {}

// ---------------------------------------------------------------------------
// GPU upload: push draw list + glyph atlas to GPU
// ---------------------------------------------------------------------------

fn ui_pipeline_target_format(
    world: &World,
    settings: &acacia_render::RenderTargetSettings,
) -> Option<wgpu::TextureFormat> {
    let Some(pipeline) = world.get_resource::<acacia_render::RenderPipeline>() else {
        return Some(settings.ldr_format);
    };
    let Some(feature) = pipeline
        .feature_info()
        .into_iter()
        .find(|feature| feature.id == "acacia::ui_overlay")
    else {
        return Some(settings.ldr_format);
    };
    let Some(target) = feature.produces.iter().find_map(|slot| match slot {
        acacia_render::PipelineSlot::Color(name) => Some(name.as_str()),
        acacia_render::PipelineSlot::Depth(_) | acacia_render::PipelineSlot::Buffer(_) => None,
    }) else {
        return Some(settings.ldr_format);
    };

    match target {
        "ldr" => Some(settings.ldr_format),
        "hdr" => Some(settings.hdr_format),
        acacia_render::FRAME_TARGET_GRAPH_OUTPUT => world
            .get_resource::<acacia_render::FrameTarget>()
            .map(|target| target.format),
        _ => None,
    }
}

pub fn ui_gpu_upload_system(world: &mut World) {
    let mut fallback_context = None;
    let frame_context_ptr = ui_frame_context_ptr(world, &mut fallback_context);
    let target_settings = world
        .get_resource::<acacia_render::RenderTargetSettings>()
        .copied()
        .unwrap_or_default();
    let Some(target_format) = ui_pipeline_target_format(world, &target_settings) else {
        return;
    };
    let depth_format = target_settings.depth_format;
    let needs_pipeline = world
        .get_resource::<UiPipelineRes>()
        .map_or(true, |pipeline| {
            pipeline.target_format != target_format || pipeline.depth_format != depth_format
        });

    if needs_pipeline {
        if let Some(gpu) = world.get_resource::<acacia_gpu::GpuDevice>() {
            let pipeline_res = UiPipelineRes::new(gpu, target_format, depth_format);
            world.insert_resource(pipeline_res);
        }
    }

    let Some(draw_list) = world.get_resource::<UiDrawList>() else {
        return;
    };
    if draw_list.batches.is_empty() {
        return;
    }
    let draw_list_ptr: *const UiDrawList = draw_list;

    let Some(gpu) = world.get_resource::<acacia_gpu::GpuDevice>() else {
        return;
    };
    let gpu_ptr: *const acacia_gpu::GpuDevice = gpu;

    let asset_server_ptr = world
        .get_resource::<AssetServer>()
        .map(|server| server as *const AssetServer)
        .unwrap_or(std::ptr::null());
    let image_resolvers_ptr = world
        .get_resource::<UiImageResolvers>()
        .map(|resolvers| resolvers as *const UiImageResolvers)
        .unwrap_or(std::ptr::null());

    let Some(pipeline_res) = world.get_resource::<UiPipelineRes>() else {
        return;
    };
    let pipeline_ptr: *const UiPipelineRes = pipeline_res;

    let Some(atlas) = world.get_resource_mut::<GlyphAtlas>() else {
        return;
    };
    let atlas_ptr: *mut GlyphAtlas = atlas;

    let frame_context = unsafe { &*frame_context_ptr };
    let (vp_w, vp_h) = frame_context
        .window_sizes
        .get(&PRIMARY_WINDOW_ID)
        .copied()
        .unwrap_or((1920.0, 1080.0));
    let view_matrix_count = ui_view_matrix_count(world);

    let mut upload_scratch = world
        .remove_resource::<UiGpuUploadScratch>()
        .unwrap_or_default();
    unsafe {
        ui_image_keys_into(
            &*draw_list_ptr,
            &mut upload_scratch.image_keys,
            &mut upload_scratch.image_key_seen,
        );
    }
    ui_screen_view_matrices_into(world, &mut upload_scratch.screen_view_matrices);

    let Some(gpu_buffers) = world.get_resource_mut::<UiGpuBuffers>() else {
        world.insert_resource(upload_scratch);
        return;
    };

    // SAFETY: All pointed-to resources occupy separate slots in the resource map.
    // We only write through gpu_buffers and atlas (clear_dirty), which are disjoint.
    unsafe {
        let draw_list = &*draw_list_ptr;
        let gpu = &*gpu_ptr;
        let pipeline_res = &*pipeline_ptr;
        let atlas = &mut *atlas_ptr;

        let device = gpu.device();
        let queue = gpu.queue();

        gpu_buffers.ensure_buffers(
            device,
            view_matrix_count,
            draw_list.rect_instances.len(),
            draw_list.text_instances.len(),
            draw_list.shadow_instances.len(),
            draw_list.image_instances.len(),
            pipeline_res,
        );
        gpu_buffers.ensure_atlas(device, atlas.width(), atlas.height(), pipeline_res);
        resolve_referenced_ui_images_into(
            gpu_buffers,
            if asset_server_ptr.is_null() {
                None
            } else {
                Some(&*asset_server_ptr)
            },
            device,
            queue,
            pipeline_res,
            &upload_scratch.image_keys,
            if image_resolvers_ptr.is_null() {
                None
            } else {
                Some(&*image_resolvers_ptr)
            },
            &mut upload_scratch.resolved_image_uvs,
        );
        let image_instances = if upload_scratch.resolved_image_uvs.is_empty() {
            &draw_list.image_instances
        } else {
            resolved_ui_image_instances_into(
                draw_list,
                &upload_scratch.resolved_image_uvs,
                &mut upload_scratch.resolved_image_instances,
            );
            &upload_scratch.resolved_image_instances
        };
        gpu_buffers.upload_view_matrix(queue, vp_w, vp_h);
        for (view_index, [width, height]) in &upload_scratch.screen_view_matrices {
            gpu_buffers.upload_orthographic_view_matrix_at(queue, *view_index, *width, *height);
        }
        gpu_buffers.upload_shadow_instances(queue, &draw_list.shadow_instances);
        gpu_buffers.upload_rect_instances(queue, &draw_list.rect_instances);
        gpu_buffers.upload_text_instances(queue, &draw_list.text_instances);
        gpu_buffers.upload_image_instances(queue, image_instances);

        if atlas.is_dirty() {
            gpu_buffers.upload_atlas(queue, atlas.data(), atlas.width(), atlas.height());
            atlas.clear_dirty();
        }
    }
    world.insert_resource(upload_scratch);
}

/// Like [`ui_gpu_upload_system`] but accepts an external GPU device reference
/// instead of reading it from the world. Use this when the `GpuDevice` is not
/// stored as a world resource (e.g. in the editor where it lives on the engine
/// struct behind an `Arc`).
pub fn ui_gpu_upload_with_device(world: &mut World, gpu: &acacia_gpu::GpuDevice) {
    let mut fallback_context = None;
    let frame_context_ptr = ui_frame_context_ptr(world, &mut fallback_context);
    let target_settings = world
        .get_resource::<acacia_render::RenderTargetSettings>()
        .copied()
        .unwrap_or_default();
    let Some(target_format) = ui_pipeline_target_format(world, &target_settings) else {
        return;
    };
    let depth_format = target_settings.depth_format;
    let needs_pipeline = world
        .get_resource::<UiPipelineRes>()
        .map_or(true, |pipeline| {
            pipeline.target_format != target_format || pipeline.depth_format != depth_format
        });

    if needs_pipeline {
        let pipeline_res = UiPipelineRes::new(gpu, target_format, depth_format);
        world.insert_resource(pipeline_res);
    }

    let Some(draw_list) = world.get_resource::<UiDrawList>() else {
        return;
    };
    if draw_list.batches.is_empty() {
        return;
    }
    let draw_list_ptr: *const UiDrawList = draw_list;

    let asset_server_ptr = world
        .get_resource::<AssetServer>()
        .map(|server| server as *const AssetServer)
        .unwrap_or(std::ptr::null());
    let image_resolvers_ptr = world
        .get_resource::<UiImageResolvers>()
        .map(|resolvers| resolvers as *const UiImageResolvers)
        .unwrap_or(std::ptr::null());

    let Some(pipeline_res) = world.get_resource::<UiPipelineRes>() else {
        return;
    };
    let pipeline_ptr: *const UiPipelineRes = pipeline_res;

    let Some(atlas) = world.get_resource_mut::<GlyphAtlas>() else {
        return;
    };
    let atlas_ptr: *mut GlyphAtlas = atlas;

    let frame_context = unsafe { &*frame_context_ptr };
    let (vp_w, vp_h) = frame_context
        .window_sizes
        .get(&PRIMARY_WINDOW_ID)
        .copied()
        .unwrap_or((1920.0, 1080.0));
    let view_matrix_count = ui_view_matrix_count(world);

    let mut upload_scratch = world
        .remove_resource::<UiGpuUploadScratch>()
        .unwrap_or_default();
    unsafe {
        ui_image_keys_into(
            &*draw_list_ptr,
            &mut upload_scratch.image_keys,
            &mut upload_scratch.image_key_seen,
        );
    }
    ui_screen_view_matrices_into(world, &mut upload_scratch.screen_view_matrices);

    let Some(gpu_buffers) = world.get_resource_mut::<UiGpuBuffers>() else {
        world.insert_resource(upload_scratch);
        return;
    };

    // SAFETY: All pointed-to resources occupy separate slots in the resource map.
    unsafe {
        let draw_list = &*draw_list_ptr;
        let pipeline_res = &*pipeline_ptr;
        let atlas = &mut *atlas_ptr;

        let device = gpu.device();
        let queue = gpu.queue();

        gpu_buffers.ensure_buffers(
            device,
            view_matrix_count,
            draw_list.rect_instances.len(),
            draw_list.text_instances.len(),
            draw_list.shadow_instances.len(),
            draw_list.image_instances.len(),
            pipeline_res,
        );
        gpu_buffers.ensure_atlas(device, atlas.width(), atlas.height(), pipeline_res);
        resolve_referenced_ui_images_into(
            gpu_buffers,
            if asset_server_ptr.is_null() {
                None
            } else {
                Some(&*asset_server_ptr)
            },
            device,
            queue,
            pipeline_res,
            &upload_scratch.image_keys,
            if image_resolvers_ptr.is_null() {
                None
            } else {
                Some(&*image_resolvers_ptr)
            },
            &mut upload_scratch.resolved_image_uvs,
        );
        let image_instances = if upload_scratch.resolved_image_uvs.is_empty() {
            &draw_list.image_instances
        } else {
            resolved_ui_image_instances_into(
                draw_list,
                &upload_scratch.resolved_image_uvs,
                &mut upload_scratch.resolved_image_instances,
            );
            &upload_scratch.resolved_image_instances
        };
        gpu_buffers.upload_view_matrix(queue, vp_w, vp_h);
        for (view_index, [width, height]) in &upload_scratch.screen_view_matrices {
            gpu_buffers.upload_orthographic_view_matrix_at(queue, *view_index, *width, *height);
        }
        gpu_buffers.upload_shadow_instances(queue, &draw_list.shadow_instances);
        gpu_buffers.upload_rect_instances(queue, &draw_list.rect_instances);
        gpu_buffers.upload_text_instances(queue, &draw_list.text_instances);
        gpu_buffers.upload_image_instances(queue, image_instances);

        if atlas.is_dirty() {
            gpu_buffers.upload_atlas(queue, atlas.data(), atlas.width(), atlas.height());
            atlas.clear_dirty();
        }
    }
    world.insert_resource(upload_scratch);
}

pub(super) fn ui_image_keys_into(
    draw_list: &UiDrawList,
    keys: &mut Vec<String>,
    seen: &mut HashSet<String>,
) {
    keys.clear();
    seen.clear();
    for batch in &draw_list.batches {
        if batch.kind != BatchKind::Image || batch.instance_count == 0 {
            continue;
        }
        let Some(key) = batch.image_key.as_deref() else {
            continue;
        };
        if seen.insert(key.to_string()) {
            keys.push(key.to_string());
        }
    }
    seen.clear();
}

fn ui_view_matrix_count(world: &World) -> usize {
    let mut max_index = 0u32;
    if let Some(list) = world.get_resource::<UiOverlayDrawList>() {
        max_index = max_index.max(max_view_index(&list.entries));
    }
    if let Some(list) = world.get_resource::<UiScreenCameraDrawList>() {
        max_index = max_index.max(max_view_index(&list.entries));
    }
    if let Some(list) = world.get_resource::<UiWorldSpaceDrawList>() {
        max_index = max_index.max(max_view_index(&list.entries));
    }
    max_index as usize + 1
}

fn max_view_index(entries: &[UiCanvasDrawEntry]) -> u32 {
    entries
        .iter()
        .map(|entry| entry.view_index)
        .max()
        .unwrap_or(0)
}

fn ui_screen_view_matrices_into(world: &World, matrices: &mut Vec<(usize, [f32; 2])>) {
    matrices.clear();
    if let Some(list) = world.get_resource::<UiOverlayDrawList>() {
        push_screen_view_matrices(matrices, &list.entries);
    }
    if let Some(list) = world.get_resource::<UiScreenCameraDrawList>() {
        push_screen_view_matrices(matrices, &list.entries);
    }
}

fn push_screen_view_matrices(matrices: &mut Vec<(usize, [f32; 2])>, entries: &[UiCanvasDrawEntry]) {
    for entry in entries {
        if entry.view_index == 0 {
            continue;
        }
        matrices.push((entry.view_index as usize, entry.layout_size));
    }
}

fn resolve_referenced_ui_images_into(
    gpu_buffers: &mut UiGpuBuffers,
    asset_server: Option<&AssetServer>,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    pipeline_res: &UiPipelineRes,
    image_keys: &[String],
    image_resolvers: Option<&UiImageResolvers>,
    sprite_uvs: &mut HashMap<String, ResolvedUiImage>,
) {
    sprite_uvs.clear();
    let Some(asset_server) = asset_server else {
        return;
    };

    for key in image_keys {
        if let Some(image_resolvers) = image_resolvers {
            let resolved = {
                let mut context = UiImageResolveContext {
                    gpu_buffers,
                    asset_server,
                    device,
                    queue,
                    pipeline_res,
                };
                image_resolvers.resolve(&mut context, key)
            };
            if let Some(resolved) = resolved {
                sprite_uvs.insert(key.clone(), resolved);
                continue;
            }
        }
        if gpu_buffers.image_bind_group(key).is_some() {
            continue;
        }
        let Ok(handle) = asset_server.load_key::<Image>(key) else {
            continue;
        };
        let Some(image) = handle.get() else {
            continue;
        };
        gpu_buffers.ensure_image_texture(device, queue, pipeline_res, key, &image);
    }
}

pub(super) fn resolved_ui_image_instances_into(
    draw_list: &UiDrawList,
    sprite_uvs: &HashMap<String, ResolvedUiImage>,
    output: &mut Vec<UiTextInstance>,
) {
    output.clear();
    output.extend_from_slice(&draw_list.image_instances);
    resolve_ui_image_instances_in_place(draw_list, sprite_uvs, output);
}

fn resolve_ui_image_instances_in_place(
    draw_list: &UiDrawList,
    sprite_uvs: &HashMap<String, ResolvedUiImage>,
    instances: &mut [UiTextInstance],
) {
    for batch in &draw_list.batches {
        if batch.kind != BatchKind::Image || batch.instance_count == 0 {
            continue;
        }
        let Some(key) = batch.image_key.as_deref() else {
            continue;
        };
        let Some(resolved) = sprite_uvs.get(key) else {
            continue;
        };
        let start = batch.instance_start as usize;
        let end = start
            .saturating_add(batch.instance_count as usize)
            .min(instances.len());
        for instance in &mut instances[start..end] {
            instance.uv_min = resolved.uv_min;
            instance.uv_max = resolved.uv_max;
        }
    }
}
