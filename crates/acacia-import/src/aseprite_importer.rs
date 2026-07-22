//! `.aseprite` / `.ase` importer.
//!
//! Parses an Aseprite source file via the `asefile` crate, composites the
//! visible layers per frame, packs the resulting frames into a single atlas
//! page, and emits:
//! - one packed `Image` (the atlas texture) at the primary `asset_id`,
//! - one `StoredSprite` per frame (with the rect inside the page),
//! - one `StoredTextureAtlas` aggregating the per-sprite metadata,
//! - one `StoredAnimationClip2D` per Aseprite tag (or a single default
//!   animation covering all frames when the file has no tags).
//!
//! Slice metadata is honored when a slice spans the whole animation: the
//! slice's pivot maps to the per-frame normalized pivot, and `slice9` maps
//! to the 9-patch `border`. Per-frame slice keys (varying within an
//! animation) are not yet supported — the first key wins.
//!
//! Frames are emitted at the full canvas size (no per-frame alpha trim).
//! Trim packing can be added later if pack density becomes a concern; the
//! current shape keeps slice pivot math simple (pivot is relative to the
//! untrimmed canvas).
//!
//! The importer writes every per-frame duration explicitly; the runtime loader
//! converts them into cumulative `frame_offsets`.

use std::fs;
use std::path::{Path, PathBuf};

use acacia_asset::{
    hash_bytes, AssetRegistryError, ImportContext, ImportOutput, ImportResult, ImportStage,
    Importer, ImporterMetadata,
};
use acacia_render2d::rect2::Rect2;
use acacia_render2d::sprite_asset::{
    PlaybackDirection, StoredAnimationClip2D, STORED_ANIMATION_CLIP_2D_SCHEMA_V1,
};
use acacia_render2d::LoopMode;
use glam::Vec2;
use image::RgbaImage;

use crate::compression::{
    compress_mip, premultiply_srgb_bytes, InputColorSpace, ATEX_MAGIC, ATEX_V1,
};
use crate::sprite_emit::{
    emit_sprite_outputs, encode_stored, map_color_space, map_filter, map_wrap, sprite_fragment,
    StoredSpriteCommon,
};
use crate::sprite_settings::{SidecarColorSpace, SidecarFilter, SidecarWrap};
use crate::sprite_slicing::SpriteEmission;

pub const ASEPRITE_IMPORTER_FINGERPRINT: &str = "binary-value";

pub struct AsepriteImporter;

impl Importer for AsepriteImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata {
            id: "aseprite",
            algorithm_version: ASEPRITE_IMPORTER_FINGERPRINT,
            package: "acacia-render2d",
            extensions: &["aseprite", "ase"],
            stage: ImportStage::Source,
        }
    }

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        let source_path = PathBuf::from(&ctx.source_path);
        let source_bytes = fs::read(&source_path)?;

        let file = asefile::AsepriteFile::read(&source_bytes[..]).map_err(|err| {
            AssetRegistryError::Import(format!(
                "failed to parse aseprite '{}': {err}",
                source_path.display()
            ))
        })?;

        let canvas_w = file.width() as u32;
        let canvas_h = file.height() as u32;
        let num_frames = file.num_frames();

        if canvas_w == 0 || canvas_h == 0 {
            return Err(AssetRegistryError::Import(format!(
                "aseprite '{}' has zero-sized canvas",
                source_path.display()
            )));
        }
        if num_frames == 0 {
            return Err(AssetRegistryError::Import(format!(
                "aseprite '{}' contains no frames",
                source_path.display()
            )));
        }

        // Composite each frame into RGBA8, recording per-frame duration.
        // We convert the asefile-pulled `image 0.24` RgbaImage to the
        // workspace's `image 0.25` RgbaImage via raw-byte transit.
        let mut frame_images: Vec<RgbaImage> = Vec::with_capacity(num_frames as usize);
        let mut frame_durations_ms: Vec<u32> = Vec::with_capacity(num_frames as usize);
        for i in 0..num_frames {
            let frame = file.frame(i);
            let composed = frame.image();
            let (w, h) = composed.dimensions();
            let raw = composed.into_raw();
            let rgba = RgbaImage::from_raw(w, h, raw).ok_or_else(|| {
                AssetRegistryError::Import(format!(
                    "frame {i} of '{}' produced inconsistent pixel data",
                    source_path.display()
                ))
            })?;
            frame_images.push(rgba);
            frame_durations_ms.push(frame.duration());
        }

        // Pack frames using crunch. All frames share the same canvas size,
        // so we lay them out at full size (no per-frame trim) to keep slice
        // pivot math relative to the canvas.
        let padding: u32 = 1;
        let max_size: usize = 4096;
        let pack_input: Vec<crunch::Item<usize>> = (0..num_frames as usize)
            .map(|idx| {
                crunch::Item::new(
                    idx,
                    (canvas_w + padding) as usize,
                    (canvas_h + padding) as usize,
                    crunch::Rotation::None,
                )
            })
            .collect();
        let packed = crunch::pack_into_po2(max_size, pack_input).map_err(|err| {
            AssetRegistryError::Import(format!(
                "aseprite '{}' frame pack failed: {err:?}",
                source_path.display()
            ))
        })?;

        let page_w = packed.w as u32;
        let page_h = packed.h as u32;
        let mut page = RgbaImage::new(page_w, page_h);

        // (frame_index, rect-in-page) — recorded so the emission step can
        // build SpriteEmission entries in stable frame order.
        let mut frame_rects: Vec<Option<Rect2>> = vec![None; num_frames as usize];
        for item in &packed.items {
            let idx = item.data;
            let dst_x = item.rect.x as u32;
            let dst_y = item.rect.y as u32;
            let frame = &frame_images[idx];
            for y in 0..canvas_h {
                for x in 0..canvas_w {
                    let pixel = frame.get_pixel(x, y);
                    page.put_pixel(dst_x + x, dst_y + y, *pixel);
                }
            }
            frame_rects[idx] = Some(Rect2::new(
                Vec2::new(dst_x as f32, dst_y as f32),
                Vec2::new((dst_x + canvas_w) as f32, (dst_y + canvas_h) as f32),
            ));
        }

        // Pre-compute per-frame pivot/border overrides from slices that
        // span the whole animation. A slice with a single key starting at
        // frame 0 applies to every frame in [from_frame, num_frames). Slice
        // pivot is expressed in pixels relative to the slice origin; we
        // normalize to [0, 1] within the canvas.
        let mut frame_overrides: Vec<FrameOverride> =
            vec![FrameOverride::default(); num_frames as usize];
        for slice in file.slices() {
            let Some(key) = slice.keys.first() else {
                continue;
            };
            let start = key.from_frame as usize;
            if start >= num_frames as usize {
                continue;
            }
            if let Some(pivot) = key.pivot {
                let canvas_w_f = canvas_w as f32;
                let canvas_h_f = canvas_h as f32;
                let nx = (key.origin.0 as f32 + pivot.0 as f32) / canvas_w_f;
                let ny = (key.origin.1 as f32 + pivot.1 as f32) / canvas_h_f;
                let nx = nx.clamp(0.0, 1.0);
                let ny = ny.clamp(0.0, 1.0);
                for frame in &mut frame_overrides[start..] {
                    frame.pivot = Some([nx, ny]);
                }
            }
            if let Some(s9) = key.slice9.as_ref() {
                let left = s9.center_x as f32;
                let top = s9.center_y as f32;
                let right = key.size.0 as f32 - left - s9.center_width as f32;
                let bottom = key.size.1 as f32 - top - s9.center_height as f32;
                let border = [left.max(0.0), top.max(0.0), right.max(0.0), bottom.max(0.0)];
                for frame in &mut frame_overrides[start..] {
                    frame.border = Some(border);
                }
            }
        }

        // Build SpriteEmissions in frame order.
        let mut emissions: Vec<SpriteEmission> = Vec::with_capacity(num_frames as usize);
        for (i, slot) in frame_rects.iter().enumerate() {
            let Some(rect) = slot else {
                return Err(AssetRegistryError::Import(format!(
                    "aseprite '{}' frame {i} did not get packed",
                    source_path.display()
                )));
            };
            let name = format!("frame_{i:03}");
            let pivot = frame_overrides[i]
                .pivot
                .map(|p| Vec2::new(p[0], p[1]))
                .unwrap_or(Vec2::new(0.5, 0.5));
            emissions.push(SpriteEmission {
                id_basis: name.clone(),
                name,
                rect: *rect,
                trim_rect: None,
                pivot,
                border: frame_overrides[i].border,
                mesh: None,
                physics: None,
            });
        }

        // Encode the atlas page as an ATEX texture. Aseprite content is
        // authored in sRGB; we treat it as such by default.
        let texture_format = ctx.active_profile.texture_format;
        let rgba_bytes: Vec<u8> = page.into_raw();
        let mut working_bytes = rgba_bytes.clone();
        premultiply_srgb_bytes(&mut working_bytes);
        let mip = compress_mip(
            &working_bytes,
            page_w,
            page_h,
            texture_format,
            InputColorSpace::Srgb,
        )
        .map_err(AssetRegistryError::Import)?;
        let pixel_format = mip.format;

        let cache_bin = ctx.cache_path(ctx.asset_id);
        let cache_bin_path = Path::new(&cache_bin);
        let cache_parent = cache_bin_path.parent().ok_or_else(|| {
            AssetRegistryError::Import("aseprite cache path has no parent".to_string())
        })?;
        fs::create_dir_all(cache_parent)?;
        let texture_path = cache_parent.join(format!("{}.tex", ctx.asset_id));

        let mut tex_data: Vec<u8> = Vec::new();
        tex_data.extend_from_slice(ATEX_MAGIC);
        tex_data.extend_from_slice(&ATEX_V1.to_le_bytes());
        tex_data.extend_from_slice(&page_w.to_le_bytes());
        tex_data.extend_from_slice(&page_h.to_le_bytes());
        tex_data.extend_from_slice(&pixel_format.to_le_bytes());
        tex_data.extend_from_slice(&1u32.to_le_bytes()); // mip count = 1
        let mip_len = mip.data.len() as u32;
        tex_data.extend_from_slice(&mip_len.to_le_bytes());
        tex_data.extend_from_slice(&mip.data);
        fs::write(&texture_path, &tex_data)?;
        let texture_hash = hash_bytes(&tex_data);

        let primary = ImportOutput {
            asset_id: ctx.asset_id,
            subasset: None,
            type_name: "Texture".to_string(),
            output_path: texture_path.to_string_lossy().to_string(),
            output_hash: texture_hash.clone(),
            dependencies: Vec::new(),
        };

        // Emit sprite + atlas subassets via the shared helper.
        let common = StoredSpriteCommon {
            pixels_per_unit: 100.0,
            color_space: map_color_space(Some(SidecarColorSpace::Srgb)),
            premultiplied: true,
            filter: map_filter(Some(SidecarFilter::Nearest)),
            wrap: map_wrap(Some(SidecarWrap::Clamp)),
            normal_map: None,
        };
        let mut sprite_and_atlas =
            emit_sprite_outputs(ctx, ctx.asset_id, page_w, page_h, &emissions, &common)?;

        // Build one StoredAnimationClip2D per tag (or one default animation
        // covering all frames when there are no tags). Frames reference the
        // sprite subasset ids derived above via `ctx.subasset_id`.
        let frame_sprite_ids: Vec<acacia_core::AssetId> = (0..num_frames as usize)
            .map(|i| {
                let basis = format!("frame_{i:03}");
                ctx.subasset_id(&sprite_fragment(&basis))
            })
            .collect();

        let mut animation_outputs: Vec<ImportOutput> = Vec::new();
        if file.num_tags() == 0 {
            let durations_ms: Vec<u32> = frame_durations_ms.clone();
            let out = write_animation_output(
                ctx,
                "default",
                &frame_sprite_ids,
                &durations_ms,
                LoopMode::Loop,
                PlaybackDirection::Forward,
            )?;
            animation_outputs.push(out);
        } else {
            for tag_idx in 0..file.num_tags() {
                let tag = file.tag(tag_idx);
                let from = tag.from_frame() as usize;
                let to = tag.to_frame() as usize;
                if from >= num_frames as usize || to >= num_frames as usize || to < from {
                    return Err(AssetRegistryError::Import(format!(
                        "aseprite '{}' tag '{}' has out-of-range frame indices ({from}..={to}, num_frames={num_frames})",
                        source_path.display(),
                        tag.name(),
                    )));
                }
                let frames = &frame_sprite_ids[from..=to];
                let durations = &frame_durations_ms[from..=to];
                let direction = match tag.animation_direction() {
                    asefile::AnimationDirection::Forward => PlaybackDirection::Forward,
                    asefile::AnimationDirection::Reverse => PlaybackDirection::Reverse,
                    asefile::AnimationDirection::PingPong => PlaybackDirection::PingPong,
                };
                let tag_label = if tag.name().is_empty() {
                    format!("tag_{tag_idx}")
                } else {
                    tag.name().to_string()
                };
                let out = write_animation_output(
                    ctx,
                    &tag_label,
                    frames,
                    durations,
                    LoopMode::Loop,
                    direction,
                )?;
                animation_outputs.push(out);
            }
        }

        let mut outputs = Vec::with_capacity(1 + sprite_and_atlas.len() + animation_outputs.len());
        outputs.push(primary);
        outputs.append(&mut sprite_and_atlas);
        outputs.append(&mut animation_outputs);

        Ok(ImportResult { outputs })
    }
}

#[derive(Default, Clone)]
struct FrameOverride {
    pivot: Option<[f32; 2]>,
    border: Option<[f32; 4]>,
}

fn write_animation_output(
    ctx: &ImportContext,
    label: &str,
    frame_ids: &[acacia_core::AssetId],
    durations_ms: &[u32],
    loop_mode: LoopMode,
    direction: PlaybackDirection,
) -> Result<ImportOutput, AssetRegistryError> {
    debug_assert_eq!(frame_ids.len(), durations_ms.len());

    let durations_secs: Vec<f32> = durations_ms.iter().map(|ms| *ms as f32 / 1000.0).collect();
    if durations_secs
        .iter()
        .any(|duration| !duration.is_finite() || *duration <= 0.0)
    {
        return Err(AssetRegistryError::Import(format!(
            "animation '{label}' contains a non-positive frame duration"
        )));
    }

    let stored = StoredAnimationClip2D {
        schema: STORED_ANIMATION_CLIP_2D_SCHEMA_V1,
        frames: frame_ids.to_vec(),
        frame_durations: durations_secs,
        loop_mode,
        direction,
    };

    let bytes = encode_stored(&stored).map_err(|err| {
        AssetRegistryError::Import(format!("failed to serialize animation '{label}': {err}"))
    })?;

    let fragment = format!("animation/{label}");
    let anim_id = ctx.subasset_id(&fragment);
    let bin = ctx.cache_path(anim_id);
    let bin_path = Path::new(&bin);
    let parent = bin_path.parent().ok_or_else(|| {
        AssetRegistryError::Import("aseprite animation cache path has no parent".to_string())
    })?;
    fs::create_dir_all(parent)?;
    let output_path = parent.join(format!("{}.sprite-anim", anim_id));
    fs::write(&output_path, &bytes)?;
    let hash = hash_bytes(&bytes);

    // Frames are unique by construction (one sprite per Aseprite frame), so
    // no dedupe is needed; mirror the AnimationClip2D cache convention.
    let deps: Vec<acacia_core::AssetId> = frame_ids.to_vec();

    Ok(ImportOutput {
        asset_id: anim_id,
        subasset: Some(fragment),
        type_name: "AnimationClip2D".to_string(),
        output_path: output_path.to_string_lossy().to_string(),
        output_hash: hash,
        dependencies: deps,
    })
}
