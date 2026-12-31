use acacia_core::{Asset, AssetId};
use acacia_image::Texture;
use acacia_loader::AssetServer;
use std::collections::{HashMap, HashSet};

use super::UIImageUploadInput;
use super::resolvers::{ResolvedUIImage, UIImageResolveContext, source_asset_id};
use crate::gpu_buffers::UIGpuBuffers;
use crate::instance::UIImageSource;

/// Deduplicates wrong-type UI image warnings across frames while keeping the
/// tracked set bounded to the sources active in the current frame.
#[derive(Default)]
pub(super) struct WrongTypeUIImageWarnings {
    warned: HashSet<WrongTypeWarningKey>,
    current_frame: HashSet<WrongTypeWarningKey>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct WrongTypeWarningKey {
    source: UIImageSource,
    asset_id: AssetId,
    found_type: String,
}

impl WrongTypeUIImageWarnings {
    /// Emit a warning if `(source, asset_id, found_type)` has not already been
    /// warned while continuously referenced.
    pub(super) fn warn_if_new(&mut self, source: &UIImageSource, asset_id: AssetId, found_type: &str) {
        let key = WrongTypeWarningKey {
            source: source.clone(),
            asset_id,
            found_type: found_type.to_owned(),
        };
        let already_warned = self.warned.contains(&key);
        if self.current_frame.insert(key) && !already_warned {
            tracing::warn!(
                ?source,
                %asset_id,
                found_type,
                accepted_types = %format_args!(
                    "{} (or a registered UI image resolver type)",
                    Texture::TYPE_NAME
                ),
                "UI image source {source:?} references asset {asset_id} of unsupported type `{found_type}`; \
                 expected `{}` or a type handled by a registered UI image resolver",
                Texture::TYPE_NAME,
            );
        }
    }

    /// Prune any warning keys absent from the current frame.
    pub(super) fn finish_frame(&mut self) {
        std::mem::swap(&mut self.warned, &mut self.current_frame);
        self.current_frame.clear();
    }

    /// Clear all tracked warnings when no UI draw work runs in a frame.
    pub(super) fn clear(&mut self) {
        self.warned.clear();
        self.current_frame.clear();
    }
}

/// Outcome of asking registered resolvers about a catalog image source.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum ResolverOutcome {
    Resolved(ResolvedUIImage),
    ClaimedPending,
    Unclaimed,
}

/// Return `true` when `id` is not known to have a type other than `Texture`;
/// otherwise record a deduplicated wrong-type warning and return `false`.
pub(super) fn accepts_texture_asset(
    asset_server: &AssetServer,
    source: &UIImageSource,
    id: AssetId,
    wrong_type_warnings: &mut WrongTypeUIImageWarnings,
) -> bool {
    let known_type = asset_server
        .type_name_for_id(id)
        .or_else(|| asset_server.resident_type_name(id));
    let Some(found_type) = known_type else {
        return true;
    };
    if found_type == Texture::TYPE_NAME {
        return true;
    }
    wrong_type_warnings.warn_if_new(source, id, &found_type);
    false
}

/// Resolve catalog image sources with custom resolvers and a texture upload
/// callback, keeping wrong-type warnings deduplicated and bounded to the
/// current frame's sources.
pub(super) fn resolve_catalog_sources_with<S>(
    state: &mut S,
    asset_server: Option<&AssetServer>,
    image_sources: &[UIImageSource],
    wrong_type_warnings: &mut WrongTypeUIImageWarnings,
    mut resolve_custom: impl FnMut(&mut S, &UIImageSource, Option<AssetId>) -> ResolverOutcome,
    mut upload_texture: impl FnMut(&mut S, &UIImageSource, AssetId, &Texture) -> Option<ResolvedUIImage>,
    resolved_images: &mut HashMap<UIImageSource, ResolvedUIImage>,
) {
    resolved_images.clear();
    let Some(asset_server) = asset_server else {
        wrong_type_warnings.finish_frame();
        return;
    };

    for source in image_sources {
        if !source.is_catalog() {
            continue;
        }
        let asset_id = source_asset_id(asset_server, source);
        match resolve_custom(state, source, asset_id) {
            ResolverOutcome::Resolved(resolved) => {
                resolved_images.insert(source.clone(), resolved);
                continue;
            }
            ResolverOutcome::ClaimedPending => continue,
            ResolverOutcome::Unclaimed => {}
        }
        let Some(id) = asset_id else {
            continue;
        };
        if !accepts_texture_asset(asset_server, source, id, wrong_type_warnings) {
            continue;
        }
        let handle = asset_server.load::<Texture>(id);
        let Some(image) = handle.get() else {
            continue;
        };
        if let Some(resolved) = upload_texture(state, source, id, &image) {
            resolved_images.insert(source.clone(), resolved);
        }
    }
    wrong_type_warnings.finish_frame();
}

/// Make every catalog image the frame references resident, and record the UV
/// rect each one resolved to.
///
/// A catalog image is named by a key or by an asset id; a key is looked up in
/// the catalog once, and both then resolve the same way. A registered resolver
/// is asked first: a package that packs its images differently claims the
/// asset and answers with its own sub-rect. Anything no resolver claims is a
/// whole texture from the asset catalog, whose rect is the unit square; an id
/// the catalog or asset server holds as another type emits a deduplicated
/// warning and is skipped. A source that resolves to neither is simply absent
/// from the map, which leaves its batch drawn with the quad it was painted
/// with rather than with somebody else's texture.
pub(super) fn resolve_referenced_ui_images_into(
    gpu_buffers: &mut UIGpuBuffers,
    input: UIImageUploadInput<'_>,
    resolved_images: &mut HashMap<UIImageSource, ResolvedUIImage>,
    wrong_type_warnings: &mut WrongTypeUIImageWarnings,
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
    if let Some(coverage) = coverage.as_deref_mut() {
        coverage.retain_wanted();
    }
    let Some(server) = asset_server else {
        resolved_images.clear();
        wrong_type_warnings.finish_frame();
        return;
    };

    resolve_catalog_sources_with(
        gpu_buffers,
        Some(server),
        image_sources,
        wrong_type_warnings,
        |gpu_buffers, source, asset_id| {
            let Some(image_resolvers) = image_resolvers else {
                return ResolverOutcome::Unclaimed;
            };
            let mut context =
                UIImageResolveContext::new(world, server, source, asset_id, gpu, pipeline_res, gpu_buffers);
            if let Some(resolved) = image_resolvers.resolve(&mut context) {
                return ResolverOutcome::Resolved(resolved);
            }
            if context.is_claimed() {
                ResolverOutcome::ClaimedPending
            } else {
                ResolverOutcome::Unclaimed
            }
        },
        |gpu_buffers, source, id, image| {
            if let (Some(coverage), Some(key)) = (coverage.as_deref_mut(), source.asset_key()) {
                coverage.record(key, image);
            }
            if !gpu_buffers.has_image_source(source) {
                match gpu_buffers.ensure_asset_image_source_texture(gpu, pipeline_res, source, id, image) {
                    Ok(_) => {}
                    Err(error) => {
                        tracing::warn!(%error, ?source, "failed to upload a UI image");
                        return None;
                    }
                }
            }
            gpu_buffers
                .has_image_source(source)
                .then(|| ordinary_image_resolution(image))
        },
        resolved_images,
    );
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
