use acacia_core::Asset;
use acacia_image::Texture;
use std::collections::HashMap;

use super::UIImageUploadInput;
use super::resolvers::{ResolvedUIImage, UIImageResolveContext, source_asset_id};
use crate::gpu_buffers::UIGpuBuffers;
use crate::instance::UIImageSource;

/// Make every catalog image the frame references resident, and record the UV
/// rect each one resolved to.
///
/// A catalog image is named by a key or by an asset id; a key is looked up in
/// the catalog once, and both then resolve the same way. A registered resolver
/// is asked first: a package that packs its images differently claims the
/// asset and answers with its own sub-rect. Anything no resolver claims is a
/// whole texture from the asset catalog, whose rect is the unit square; an id
/// the catalog holds as another type is none. A source that resolves to
/// neither is simply absent from the map, which leaves its batch drawn with
/// the quad it was painted with rather than with somebody else's texture.
pub(super) fn resolve_referenced_ui_images_into(
    gpu_buffers: &mut UIGpuBuffers,
    input: UIImageUploadInput<'_>,
    resolved_images: &mut HashMap<UIImageSource, ResolvedUIImage>,
) {
    let UIImageUploadInput {
        world,
        asset_server,
        gpu,
        pipeline_res,
        image_sources,
        image_resolvers,
        mut coverage,
    } = input;
    resolved_images.clear();
    if let Some(coverage) = coverage.as_deref_mut() {
        coverage.retain_wanted();
    }
    let Some(asset_server) = asset_server else {
        return;
    };

    for source in image_sources {
        if !source.is_catalog() {
            continue;
        }
        let asset_id = source_asset_id(asset_server, source);
        if let Some(image_resolvers) = image_resolvers {
            let resolved = {
                let mut context =
                    UIImageResolveContext::new(world, asset_server, source, asset_id, gpu, pipeline_res, gpu_buffers);
                image_resolvers.resolve(&mut context)
            };
            if let Some(resolved) = resolved {
                resolved_images.insert(source.clone(), resolved);
                continue;
            }
        }
        let Some(id) = asset_id else {
            continue;
        };
        if asset_server
            .type_name_for_id(id)
            .is_some_and(|type_name| type_name != Texture::TYPE_NAME)
        {
            continue;
        }
        let handle = asset_server.load::<Texture>(id);
        let Some(image) = handle.get() else {
            continue;
        };
        if let (Some(coverage), Some(key)) = (coverage.as_deref_mut(), source.asset_key()) {
            coverage.record(key, &image);
        }
        if !gpu_buffers.has_image_source(source) {
            match gpu_buffers.ensure_asset_image_source_texture(gpu, pipeline_res, source, id, &image) {
                Ok(_) => {}
                Err(error) => {
                    tracing::warn!(%error, ?source, "failed to upload a UI image");
                    continue;
                }
            }
        }
        if gpu_buffers.has_image_source(source) {
            resolved_images.insert(source.clone(), ordinary_image_resolution(&image));
        }
    }
}

/// Record the natural size of every dynamic source the frame draws.
///
/// A dynamic source has no catalog key to resolve and never will: its pixels
/// come from its owner. It does have a natural size, and paint already knows
/// it -- the texture the owner's last admitted frame landed in was created at
/// that frame's dimensions and is recreated whenever they change, so the
/// texture's extent *is* the frame's size. Reporting it through the same
/// resolution map the catalog answers into is what lets one fit resolver
/// letterbox an attached video instead of stretching it, without paint reading
/// anything about clips, clocks or codecs.
///
/// A source with no frame yet is simply absent, which fits to the quad.
///
/// A planar source's owner fits its frame itself, through the transform
/// from quad to plane, so that transform is recorded beside it: it is where
/// the picture's box is.
pub(super) fn resolve_dynamic_ui_images_into(
    gpu_buffers: &UIGpuBuffers,
    image_sources: &[UIImageSource],
    resolved_images: &mut HashMap<UIImageSource, ResolvedUIImage>,
    sample_transforms: &mut HashMap<UIImageSource, [f32; 6]>,
) {
    sample_transforms.clear();
    for source in image_sources {
        if !matches!(source, UIImageSource::Dynamic(_)) {
            continue;
        }
        if let Some(transform) = gpu_buffers.planar_sample_transform(source) {
            sample_transforms.insert(source.clone(), transform);
        }
        let Some([width, height]) = gpu_buffers.image_source_size(source) else {
            continue;
        };
        resolved_images.insert(
            source.clone(),
            ResolvedUIImage {
                uv_min: [0.0, 0.0],
                uv_max: [1.0, 1.0],
                size_px: [width as f32, height as f32],
            },
        );
    }
}

/// A whole texture: the unit UV square, at the image's own pixel size.
pub(super) fn ordinary_image_resolution(image: &Texture) -> ResolvedUIImage {
    ResolvedUIImage {
        uv_min: [0.0, 0.0],
        uv_max: [1.0, 1.0],
        size_px: [image.width() as f32, image.height() as f32],
    }
}
