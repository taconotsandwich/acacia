use acacia_image::Texture;
use std::collections::HashMap;

use super::UIImageUploadInput;
use super::resolvers::{ResolvedUIImage, UIImageResolveContext};
use crate::gpu_buffers::UIGpuBuffers;
use crate::instance::UIImageSource;

/// Make every catalog image the frame references resident, and record the UV
/// rect each one resolved to.
///
/// A registered resolver is asked first: a package that packs its images
/// differently claims the key and answers with its own sub-rect. Anything no
/// resolver claims is a whole texture from the asset catalog, whose rect is the
/// unit square. A key that resolves to neither is simply absent from the map,
/// which leaves its batch drawn with the quad it was painted with rather than
/// with somebody else's texture.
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
        let Some(key) = source.asset_key() else {
            continue;
        };
        if let Some(image_resolvers) = image_resolvers {
            let resolved = {
                let mut context =
                    UIImageResolveContext::new(world, asset_server, source, gpu, pipeline_res, gpu_buffers);
                image_resolvers.resolve(&mut context)
            };
            if let Some(resolved) = resolved {
                resolved_images.insert(source.clone(), resolved);
                continue;
            }
        }
        let handle = if let Some((scheme, rest)) = key.split_once(':')
            && scheme.eq_ignore_ascii_case("asset")
        {
            let Ok(id) = rest.parse::<acacia_core::AssetId>() else {
                continue;
            };
            asset_server.load::<Texture>(id)
        } else if let Ok(handle) = asset_server.load_key::<Texture>(key) {
            handle
        } else {
            continue;
        };
        let Some(image) = handle.get() else {
            continue;
        };
        if let Some(coverage) = coverage.as_deref_mut() {
            coverage.record(key, &image);
        }
        if !gpu_buffers.has_image_source(source) {
            match gpu_buffers.ensure_asset_image_source_texture(gpu, pipeline_res, source, handle.id(), &image) {
                Ok(_) => {}
                Err(error) => {
                    tracing::warn!(%error, key, "failed to upload a UI image");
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
        if source.asset_key().is_some() {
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
