//! Acacia [`Importer`] implementation for Spine 4.2 `.spine-json` and `.skel`
//! skeletons with companion `.atlas` pages and multi-output subasset emission.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use acacia_animation2d::skeleton::{Skeleton2D, Skin2D};
use acacia_animation2d::tracks::AnimationClip2D;
use acacia_asset::{
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportOutput, ImportResult,
    ImportStage, Importer, ImporterMetadata, ImporterSettingField, ImporterSettingType, ImporterSettings,
    ImporterSettingsSchema,
};
use acacia_core::{Asset, AssetId, FilterMode, Rect, TextureColorSpace, TextureWrapMode};
use acacia_import_core::typed::write_output;
use acacia_import_core::{ImporterRegistry, canonical_source_input};
use acacia_import_support::compression::{
    AtexBakeOptions, bake_atex_texture, baked_extent, linear_to_srgb, resolve_texture_format, srgb_to_linear,
    storable_texture_format, target_texture_format,
};
use acacia_import_support::sprite_emit::{StoredSpriteCommon, emit_sprite_outputs_with_prefix};
use acacia_import_support::sprite_settings::TextureCompression;
use acacia_import_support::sprite_slicing::SpriteEmission;
use acacia_render2d::DEFAULT_PIXELS_PER_UNIT;
use glam::Vec2;

use crate::atlas::{SpineAtlas, SpineAtlasRegion, parse_spine_atlas};
use crate::convert::{SpineConvertContext, convert_spine_data, find_sequence_frame_region, region_trim_rotation_key};
use crate::json::parse_spine_json;
use crate::model::{SpineAttachment, SpineData, SpineSequence};
use crate::skel::parse_spine_skel;

pub const SPINE_IMPORTER_ALGORITHM: &str = "spine42-typed-payload-atex-acaciadata";

/// Importer settings decoded from [`ImporterSettings`] for Spine 4.2 rigs.
#[derive(Debug, Clone, PartialEq)]
pub struct SpineImportSettings {
    pub scale: f32,
    pub pixels_per_unit: f32,
    pub atlas: String,
    pub compression: TextureCompression,
}

pub fn spine_import_settings_schema() -> ImporterSettingsSchema {
    ImporterSettingsSchema::new([
        (
            "scale",
            ImporterSettingField::optional(
                ImporterSettingField::float(1.0, Some(f64::EPSILON), None).expect("valid spine scale setting"),
            ),
        ),
        (
            "pixels_per_unit",
            ImporterSettingField::optional(
                ImporterSettingField::float(f64::from(DEFAULT_PIXELS_PER_UNIT), Some(f64::EPSILON), None)
                    .expect("valid spine pixels_per_unit setting"),
            ),
        ),
        (
            "atlas",
            ImporterSettingField::optional(
                ImporterSettingField::new(ImporterSettingType::String, acacia_binary::Value::String(String::new()))
                    .expect("valid spine atlas setting"),
            ),
        ),
        (
            "compression",
            ImporterSettingField::optional(
                ImporterSettingField::choice("auto", &["auto", "none", "bc7", "astc4x4", "etc2"])
                    .expect("valid spine compression setting"),
            ),
        ),
    ])
    .expect("spine importer settings schema must be valid")
}

pub fn decode_spine_settings(settings: &ImporterSettings) -> Result<SpineImportSettings, AssetRegistryError> {
    let schema = spine_import_settings_schema();
    let materialized = schema
        .materialize_optional_defaults(settings)
        .map_err(|err| AssetRegistryError::Import(format!("invalid spine importer settings: {err}")))?;
    let values = materialized.values();
    let scale = values
        .get("scale")
        .and_then(|v| v.as_float())
        .map(|v| v as f32)
        .ok_or_else(|| AssetRegistryError::Import("invalid spine importer settings: $.scale".to_owned()))?;
    if !scale.is_finite() || scale <= 0.0 {
        return Err(AssetRegistryError::Import(
            "invalid spine importer settings: scale must be finite and > 0".to_owned(),
        ));
    }
    let pixels_per_unit = values
        .get("pixels_per_unit")
        .and_then(|v| v.as_float())
        .map(|v| v as f32)
        .ok_or_else(|| AssetRegistryError::Import("invalid spine importer settings: $.pixels_per_unit".to_owned()))?;
    if !pixels_per_unit.is_finite() || pixels_per_unit <= 0.0 {
        return Err(AssetRegistryError::Import(
            "invalid spine importer settings: pixels_per_unit must be finite and > 0".to_owned(),
        ));
    }
    let atlas = values
        .get("atlas")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_owned();
    let compression = match values.get("compression").and_then(|v| v.as_str()).unwrap_or("auto") {
        "auto" => TextureCompression::Auto,
        "none" => TextureCompression::None,
        "bc7" => TextureCompression::Bc7,
        "astc4x4" => TextureCompression::Astc4x4,
        "etc2" => TextureCompression::Etc2,
        other => {
            return Err(AssetRegistryError::Import(format!(
                "invalid spine importer settings: $.compression '{other}'"
            )));
        }
    };
    Ok(SpineImportSettings {
        scale,
        pixels_per_unit,
        atlas,
        compression,
    })
}

/// Imports Spine 4.2 `.spine-json` and `.skel` rigs (with companion `.atlas`
/// and texture pages) into Acacia `Skeleton2D`, `Skin2D`, `AnimationClip2D`,
/// `Texture`, `Sprite`, and `TextureAtlas` assets.
pub struct SpineImporter;

impl Importer for SpineImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "spine",
            SPINE_IMPORTER_ALGORITHM,
            "acacia-import-spine",
            ["spine-json", "skel"],
            ImportStage::Aggregate,
        )
    }

    fn settings_schema(&self) -> ImporterSettingsSchema {
        spine_import_settings_schema()
    }

    fn analyze(&self, request: &ImportAnalyzeRequest) -> Result<ImportAnalysis, AssetRegistryError> {
        let settings = decode_spine_settings(request.settings())?;
        let asset_root = Path::new(request.asset_root());
        let source = canonical_source_input(
            Path::new(request.source_path()),
            asset_root,
            "spine asset root",
            "Spine source",
        )?;
        let mut source_inputs = Vec::new();
        if let Some(atlas_path) = discover_atlas_path(&source, asset_root, &settings.atlas)? {
            let atlas_text = fs::read_to_string(&atlas_path)?;
            let atlas = parse_spine_atlas(&atlas_text).map_err(|err| {
                AssetRegistryError::Import(format!("failed to parse Spine atlas '{}': {err}", atlas_path.display()))
            })?;
            let atlas_dir = atlas_path.parent().unwrap_or(asset_root);
            source_inputs.push(atlas_path.clone());
            for page in &atlas.pages {
                let page_path = resolve_atlas_page_path(atlas_dir, &page.name, asset_root)?;
                if !source_inputs.contains(&page_path) {
                    source_inputs.push(page_path);
                }
            }
        }
        Ok(ImportAnalysis::new(self.metadata().algorithm_version)?.with_source_inputs(source_inputs)?)
    }

    fn execute(
        &self,
        ctx: &ImportExecuteRequest,
        _progress: &mut dyn acacia_asset::ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        let settings = decode_spine_settings(ctx.settings())?;
        let asset_root = Path::new(ctx.asset_root());
        let source = canonical_source_input(
            Path::new(ctx.source_path()),
            asset_root,
            "spine asset root",
            "Spine source",
        )?;

        let spine_data = load_spine_source(&source)?;
        let mut outputs: Vec<ImportOutput> = Vec::new();
        let mut sprite_ids_by_region: BTreeMap<String, AssetId> = BTreeMap::new();
        let mut seen_fragments: BTreeMap<String, String> = BTreeMap::new();

        let atlas = if let Some(atlas_path) = discover_atlas_path(&source, asset_root, &settings.atlas)? {
            let atlas_text = fs::read_to_string(&atlas_path)?;
            let mut parsed = parse_spine_atlas(&atlas_text).map_err(|err| {
                AssetRegistryError::Import(format!("failed to parse Spine atlas '{}': {err}", atlas_path.display()))
            })?;
            let atlas_dir = atlas_path.parent().unwrap_or(asset_root);
            let decoded_pages = emit_atlas_pages(
                ctx,
                &mut parsed,
                atlas_dir,
                asset_root,
                &settings,
                &mut seen_fragments,
                &mut outputs,
                &mut sprite_ids_by_region,
            )?;
            normalize_heterogeneous_sequences(
                ctx,
                &spine_data,
                &mut parsed,
                &decoded_pages,
                &settings,
                &mut seen_fragments,
                &mut outputs,
                &mut sprite_ids_by_region,
            )?;
            Some(parsed)
        } else {
            None
        };

        let mut skin_ids = BTreeMap::new();
        for skin in &spine_data.skins {
            if skin.name != "default" {
                let fragment = format!("skin/{}.acaciadata", sanitize_fragment(&skin.name));
                record_unique_fragment(&mut seen_fragments, &fragment, &skin.name, "skins")?;
                skin_ids.insert(skin.name.clone(), ctx.subasset_id(&fragment)?);
            }
        }
        let mut clip_ids = BTreeMap::new();
        for anim in &spine_data.animations {
            let fragment = format!("clip/{}.acaciadata", sanitize_fragment(&anim.name));
            record_unique_fragment(&mut seen_fragments, &fragment, &anim.name, "animations")?;
            clip_ids.insert(anim.name.clone(), ctx.subasset_id(&fragment)?);
        }

        let skeleton_name = source
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("skeleton")
            .to_owned();
        let resolve_sprite = |region: &str| sprite_ids_by_region.get(region).copied();
        let convert_ctx = SpineConvertContext {
            skeleton_name,
            skeleton_id: ctx.asset_id(),
            scale: settings.scale,
            skin_ids: &skin_ids,
            clip_ids: &clip_ids,
            resolve_sprite: &resolve_sprite,
        };
        let converted = convert_spine_data(&spine_data, atlas.as_ref(), &convert_ctx)
            .map_err(|err| AssetRegistryError::Import(format!("Spine conversion failed: {err}")))?;

        let skel_runtime = acacia_animation2d::engine::skeleton_from_stored(converted.skeleton.clone())
            .map_err(|err| AssetRegistryError::Import(format!("invalid Skeleton2D: {err}")))?;
        let skel_bytes = acacia_binary::typed_payload::encode(Skeleton2D::TYPE_NAME, &converted.skeleton)
            .map_err(|err| AssetRegistryError::Import(format!("failed to encode Skeleton2D: {err}")))?;
        outputs.push(write_output(
            ctx,
            ctx.asset_id(),
            None,
            Skeleton2D::TYPE_NAME,
            &skel_bytes,
            acacia_animation2d::engine::skeleton_sprite_dependencies(&skel_runtime).to_vec(),
        )?);

        for skin in &converted.skins {
            let fragment = format!("skin/{}.acaciadata", sanitize_fragment(&skin.name));
            let skin_id = ctx.subasset_id(&fragment)?;
            let skin_runtime = acacia_animation2d::engine::skin_from_stored(skin, None)
                .map_err(|err| AssetRegistryError::Import(format!("invalid Skin2D '{}': {err}", skin.name)))?;
            let bytes = acacia_binary::typed_payload::encode(Skin2D::TYPE_NAME, skin)
                .map_err(|err| AssetRegistryError::Import(format!("failed to encode Skin2D '{}': {err}", skin.name)))?;
            let mut deps = vec![ctx.asset_id()];
            deps.extend_from_slice(acacia_animation2d::engine::skin_sprite_dependencies(&skin_runtime));
            outputs.push(write_output(
                ctx,
                skin_id,
                Some(fragment),
                Skin2D::TYPE_NAME,
                &bytes,
                deps,
            )?);
        }

        for clip in &converted.clips {
            let fragment = format!("clip/{}.acaciadata", sanitize_fragment(&clip.name));
            let clip_id = ctx.subasset_id(&fragment)?;
            let bytes = acacia_binary::typed_payload::encode(AnimationClip2D::TYPE_NAME, clip).map_err(|err| {
                AssetRegistryError::Import(format!("failed to encode AnimationClip2D '{}': {err}", clip.name))
            })?;
            outputs.push(write_output(
                ctx,
                clip_id,
                Some(fragment),
                AnimationClip2D::TYPE_NAME,
                &bytes,
                vec![ctx.asset_id()],
            )?);
        }

        Ok(ImportResult { outputs })
    }
}

pub fn register(registry: &mut impl ImporterRegistry) {
    registry.register_builtin(SpineImporter);
}

fn load_spine_source(source: &Path) -> Result<SpineData, AssetRegistryError> {
    let ext = source
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if ext == "skel" {
        let bytes = fs::read(source)?;
        parse_spine_skel(&bytes).map_err(|err| {
            AssetRegistryError::Import(format!("failed to parse Spine .skel '{}': {err}", source.display()))
        })
    } else {
        let text = fs::read_to_string(source)?;
        parse_spine_json(&text).map_err(|err| {
            AssetRegistryError::Import(format!("failed to parse Spine JSON '{}': {err}", source.display()))
        })
    }
}

fn discover_atlas_path(
    source: &Path,
    asset_root: &Path,
    explicit_atlas: &str,
) -> Result<Option<PathBuf>, AssetRegistryError> {
    let parent = source.parent().unwrap_or(asset_root);
    if !explicit_atlas.is_empty() {
        let candidate = resolve_safe_relative(parent, explicit_atlas, "Spine atlas path")?;
        let canonical = canonical_source_input(&candidate, asset_root, "spine asset root", "Spine atlas")?;
        return Ok(Some(canonical));
    }
    let Some(stem) = source.file_stem().and_then(|s| s.to_str()) else {
        return Ok(None);
    };
    let sibling = parent.join(format!("{stem}.atlas"));
    if sibling.is_file() {
        let canonical = canonical_source_input(&sibling, asset_root, "spine asset root", "Spine atlas")?;
        return Ok(Some(canonical));
    }
    Ok(None)
}

fn resolve_atlas_page_path(
    atlas_dir: &Path,
    page_name: &str,
    asset_root: &Path,
) -> Result<PathBuf, AssetRegistryError> {
    let candidate = resolve_safe_relative(atlas_dir, page_name, "Spine atlas page")?;
    canonical_source_input(&candidate, asset_root, "spine asset root", "Spine atlas page image")
}

fn resolve_safe_relative(base: &Path, rel: &str, label: &str) -> Result<PathBuf, AssetRegistryError> {
    let normalized = rel.replace('\\', "/");
    let rel_path = Path::new(&normalized);
    if rel_path.as_os_str().is_empty()
        || rel_path.is_absolute()
        || rel_path.components().any(|c| {
            matches!(
                c,
                std::path::Component::Prefix(_) | std::path::Component::RootDir | std::path::Component::ParentDir
            )
        })
    {
        return Err(AssetRegistryError::Import(format!(
            "{label} '{rel}' must be a relative path inside the asset directory"
        )));
    }
    Ok(base.join(rel_path))
}

struct DecodedAtlasPage {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
    premultiplied_alpha: bool,
    filter: FilterMode,
    wrap: TextureWrapMode,
}

#[allow(clippy::too_many_arguments)]
fn emit_atlas_pages(
    ctx: &ImportExecuteRequest,
    atlas: &mut SpineAtlas,
    atlas_dir: &Path,
    asset_root: &Path,
    settings: &SpineImportSettings,
    seen_fragments: &mut BTreeMap<String, String>,
    outputs: &mut Vec<ImportOutput>,
    sprite_ids_by_region: &mut BTreeMap<String, AssetId>,
) -> Result<Vec<DecodedAtlasPage>, AssetRegistryError> {
    let target_fmt = resolve_texture_format(target_texture_format(ctx.target()), settings.compression);
    let max_size = ctx.target().max_texture_size();
    let mut decoded_pages = Vec::with_capacity(atlas.pages.len());

    for page_idx in 0..atlas.pages.len() {
        let page_name = atlas.pages[page_idx].name.clone();
        let page_pma = atlas.pages[page_idx].premultiplied_alpha;
        let page_filter = atlas.pages[page_idx].mag_filter.to_filter_mode();
        let page_wrap = atlas.pages[page_idx].repeat.to_wrap_mode();

        let page_path = resolve_atlas_page_path(atlas_dir, &page_name, asset_root)?;
        let raw_bytes = fs::read(&page_path)?;
        let decoded = image::load_from_memory(&raw_bytes).map_err(|err| {
            AssetRegistryError::Import(format!(
                "failed to decode Spine atlas page '{}': {err}",
                page_path.display()
            ))
        })?;
        let rgba = decoded.to_rgba8();
        let (img_w, img_h) = rgba.dimensions();
        if atlas.pages[page_idx].width == 0 {
            atlas.pages[page_idx].width = img_w;
        }
        if atlas.pages[page_idx].height == 0 {
            atlas.pages[page_idx].height = img_h;
        }
        let raw_pixels = rgba.into_raw();
        let (target_w, target_h) = baked_extent(img_w, img_h, max_size);
        let page_fmt = storable_texture_format(target_fmt, target_w, target_h);
        let baked = bake_atex_texture(
            raw_pixels.clone(),
            img_w,
            img_h,
            AtexBakeOptions {
                max_size,
                generate_mips: false,
                format: page_fmt,
                premultiply: !page_pma,
                input_space: TextureColorSpace::Srgb,
            },
        )
        .map_err(|err| AssetRegistryError::Import(format!("failed to bake Spine atlas page '{page_name}': {err}")))?;

        decoded_pages.push(DecodedAtlasPage {
            width: img_w,
            height: img_h,
            rgba: raw_pixels,
            premultiplied_alpha: page_pma,
            filter: page_filter,
            wrap: page_wrap,
        });

        let tex_fragment = format!("texture/page_{page_idx}.acaciadata");
        let tex_id = ctx.subasset_id(&tex_fragment)?;
        outputs.push(write_output(
            ctx,
            tex_id,
            Some(tex_fragment),
            "acacia.image.texture",
            &baked.atex,
            Vec::new(),
        )?);

        let page_w = atlas.pages[page_idx].width.max(1) as f32;
        let page_h = atlas.pages[page_idx].height.max(1) as f32;
        let sx = baked.width as f32 / page_w;
        let sy = baked.height as f32 / page_h;
        let prefix = format!("sprite/p{page_idx}");

        let page_regions: Vec<_> = atlas.regions.iter().filter(|r| r.page_index == page_idx).collect();
        let mut emissions = Vec::with_capacity(page_regions.len());
        let mut region_keys = Vec::with_capacity(page_regions.len());

        for region in page_regions {
            let (id_basis, display_label) = if region.index >= 0 {
                (
                    format!("{}_{}", sanitize_fragment(&region.name), region.index),
                    format!("{}[{}]", region.name, region.index),
                )
            } else {
                (sanitize_fragment(&region.name), region.name.clone())
            };
            let pw = region.packed_width();
            let ph = region.packed_height();
            let limit_w = img_w.min(atlas.pages[page_idx].width);
            let limit_h = img_h.min(atlas.pages[page_idx].height);
            let end_x = region.x.checked_add(pw).filter(|&ex| ex <= limit_w);
            let end_y = region.y.checked_add(ph).filter(|&ey| ey <= limit_h);
            let (Some(ex), Some(ey)) = (end_x, end_y) else {
                let rx = region.x;
                let ry = region.y;
                return Err(AssetRegistryError::Import(format!(
                    "Spine region '{display_label}' ({rx}, {ry}, {pw}x{ph}) exceeds '{page_name}' ({limit_w}x{limit_h})"
                )));
            };
            let rect = Rect::from_min_max(
                Vec2::new(region.x as f32 * sx, region.y as f32 * sy),
                Vec2::new(ex as f32 * sx, ey as f32 * sy),
            );
            let sprite_fragment = format!("{prefix}/{id_basis}.acaciadata");
            record_unique_fragment(seen_fragments, &sprite_fragment, &display_label, "atlas regions")?;
            let border = region
                .split
                .map(|[l, r, t, b]| [l as f32 * sx, b as f32 * sy, r as f32 * sx, t as f32 * sy]);
            region_keys.push((region.name.clone(), region.index));
            emissions.push(SpriteEmission {
                id_basis,
                name: region.name.clone(),
                rect,
                trim_rect: None,
                pivot: Vec2::splat(0.5),
                border,
                mesh: None,
                physics: None,
            });
        }

        let common = StoredSpriteCommon {
            pixels_per_unit: settings.pixels_per_unit * ((sx + sy) * 0.5),
            color_space: TextureColorSpace::Srgb,
            premultiplied: true,
            filter: page_filter,
            wrap: page_wrap,
            normal_map: None,
        };
        let atlas_fragment = format!("atlas/page_{page_idx}.acaciadata");
        let sprite_outputs = emit_sprite_outputs_with_prefix(
            ctx,
            tex_id,
            &atlas_fragment,
            &prefix,
            baked.width,
            baked.height,
            &emissions,
            &common,
        )?;
        for (idx, (region_name, region_index)) in region_keys.into_iter().enumerate() {
            if let Some(output) = sprite_outputs.get(idx) {
                if region_index >= 0 {
                    sprite_ids_by_region.insert(format!("{region_name}{region_index}"), output.asset_id);
                    sprite_ids_by_region.insert(format!("{region_name}_{region_index}"), output.asset_id);
                    for pad in 2..=6 {
                        sprite_ids_by_region
                            .entry(format!("{region_name}{region_index:0pad$}"))
                            .or_insert(output.asset_id);
                    }
                }
                sprite_ids_by_region.entry(region_name).or_insert(output.asset_id);
            }
        }
        outputs.extend(sprite_outputs);
    }

    Ok(decoded_pages)
}

#[allow(clippy::too_many_arguments)]
fn normalize_heterogeneous_sequences(
    ctx: &ImportExecuteRequest,
    spine_data: &SpineData,
    atlas: &mut SpineAtlas,
    decoded_pages: &[DecodedAtlasPage],
    settings: &SpineImportSettings,
    seen_fragments: &mut BTreeMap<String, String>,
    outputs: &mut Vec<ImportOutput>,
    sprite_ids_by_region: &mut BTreeMap<String, AssetId>,
) -> Result<(), AssetRegistryError> {
    let target_fmt = resolve_texture_format(target_texture_format(ctx.target()), settings.compression);
    let max_size = ctx.target().max_texture_size();
    let mut seq_idx: usize = 0;
    let mut processed: BTreeMap<(String, u32, u32, u32), ()> = BTreeMap::new();

    for skin in &spine_data.skins {
        for entry in &skin.attachments {
            let Some((path, seq)) = attachment_sequence(&entry.attachment) else {
                continue;
            };
            let dedup_key = (path.to_owned(), seq.start, seq.count, seq.digits);
            if processed.contains_key(&dedup_key) {
                continue;
            }
            processed.insert(dedup_key, ());

            let mut frame_regions: Vec<(String, SpineAtlasRegion)> = Vec::with_capacity(seq.count as usize);
            for i in 0..seq.count {
                if let Some(region) = find_sequence_frame_region(atlas, path, &seq, i) {
                    frame_regions.push((seq.frame_path(path, i), region.clone()));
                }
            }
            if frame_regions.len() < 2 {
                continue;
            }
            let first_key = region_trim_rotation_key(&frame_regions[0].1);
            if frame_regions
                .iter()
                .all(|(_, r)| region_trim_rotation_key(r) == first_key)
            {
                continue;
            }

            normalize_single_sequence(
                ctx,
                path,
                seq_idx,
                frame_regions,
                atlas,
                decoded_pages,
                settings,
                target_fmt,
                max_size,
                seen_fragments,
                outputs,
                sprite_ids_by_region,
            )?;
            seq_idx += 1;
        }
    }
    Ok(())
}

const MAX_NORMALIZED_SEQUENCE_AXIS: u32 = 16_384;
const MAX_NORMALIZED_SEQUENCE_PIXELS: usize = 67_108_864;

#[allow(clippy::too_many_arguments)]
fn normalize_single_sequence(
    ctx: &ImportExecuteRequest,
    path: &str,
    seq_idx: usize,
    frame_regions: Vec<(String, SpineAtlasRegion)>,
    atlas: &mut SpineAtlas,
    decoded_pages: &[DecodedAtlasPage],
    settings: &SpineImportSettings,
    target_fmt: acacia_asset::TextureFormatOverride,
    max_size: u32,
    seen_fragments: &mut BTreeMap<String, String>,
    outputs: &mut Vec<ImportOutput>,
    sprite_ids_by_region: &mut BTreeMap<String, AssetId>,
) -> Result<(), AssetRegistryError> {
    let mut cell_w = 1_u32;
    let mut cell_h = 1_u32;
    for (frame_name, r) in &frame_regions {
        let rw = r.original_width.max(r.width).max(1);
        let rh = r.original_height.max(r.height).max(1);
        if rw > MAX_NORMALIZED_SEQUENCE_AXIS
            || rh > MAX_NORMALIZED_SEQUENCE_AXIS
            || r.x > MAX_NORMALIZED_SEQUENCE_AXIS
            || r.y > MAX_NORMALIZED_SEQUENCE_AXIS
        {
            return Err(AssetRegistryError::Import(format!(
                "Spine sequence '{path}' frame '{frame_name}' ({rw}x{rh}) exceeds {MAX_NORMALIZED_SEQUENCE_AXIS}"
            )));
        }
        cell_w = cell_w.max(rw);
        cell_h = cell_h.max(rh);
    }

    let frame_count = u32::try_from(frame_regions.len())
        .map_err(|_| AssetRegistryError::Import(format!("Spine sequence '{path}' frame count overflows u32")))?;
    let cols = (max_size / cell_w).max(1).min(frame_count);
    let rows = frame_count.div_ceil(cols);
    let sheet_w = cols
        .checked_mul(cell_w)
        .filter(|&w| w <= MAX_NORMALIZED_SEQUENCE_AXIS)
        .ok_or_else(|| {
            AssetRegistryError::Import(format!(
                "Spine sequence '{path}' normalized sheet width exceeds {MAX_NORMALIZED_SEQUENCE_AXIS}"
            ))
        })?;
    let sheet_h = rows
        .checked_mul(cell_h)
        .filter(|&h| h <= MAX_NORMALIZED_SEQUENCE_AXIS)
        .ok_or_else(|| {
            AssetRegistryError::Import(format!(
                "Spine sequence '{path}' normalized sheet height exceeds {MAX_NORMALIZED_SEQUENCE_AXIS}"
            ))
        })?;
    let sheet_pixels = (sheet_w as usize)
        .checked_mul(sheet_h as usize)
        .filter(|&px| px <= MAX_NORMALIZED_SEQUENCE_PIXELS)
        .ok_or_else(|| {
            AssetRegistryError::Import(format!(
                "Spine sequence '{path}' sheet ({sheet_w}x{sheet_h}) exceeds {MAX_NORMALIZED_SEQUENCE_PIXELS} pixels"
            ))
        })?;
    let sheet_bytes = sheet_pixels.checked_mul(4).ok_or_else(|| {
        AssetRegistryError::Import(format!(
            "Spine sequence '{path}' normalized sheet byte length overflows usize"
        ))
    })?;
    let mut sheet_rgba = vec![0_u8; sheet_bytes];

    let first_page = &decoded_pages[frame_regions[0].1.page_index];

    for (idx, (_, region)) in frame_regions.iter().enumerate() {
        let col = (idx as u32) % cols;
        let row = (idx as u32) / cols;
        let page = &decoded_pages[region.page_index];
        blit_untrimmed_unrotated_region(page, region, &mut sheet_rgba, sheet_w, col * cell_w, row * cell_h);
    }

    let (target_w, target_h) = baked_extent(sheet_w, sheet_h, max_size);
    let page_fmt = storable_texture_format(target_fmt, target_w, target_h);
    let baked = bake_atex_texture(
        sheet_rgba,
        sheet_w,
        sheet_h,
        AtexBakeOptions {
            max_size,
            generate_mips: false,
            format: page_fmt,
            premultiply: false,
            input_space: TextureColorSpace::Srgb,
        },
    )
    .map_err(|err| AssetRegistryError::Import(format!("failed to bake Spine sequence atlas '{path}': {err}")))?;

    let tex_fragment = format!("texture/seq_{seq_idx}.acaciadata");
    let tex_id = ctx.subasset_id(&tex_fragment)?;
    outputs.push(write_output(
        ctx,
        tex_id,
        Some(tex_fragment),
        "acacia.image.texture",
        &baked.atex,
        Vec::new(),
    )?);

    let sx = baked.width as f32 / sheet_w.max(1) as f32;
    let sy = baked.height as f32 / sheet_h.max(1) as f32;
    let prefix = format!("sprite/seq{seq_idx}");
    let mut emissions = Vec::with_capacity(frame_regions.len());

    for (idx, (frame_name, _)) in frame_regions.iter().enumerate() {
        let col = (idx as u32) % cols;
        let row = (idx as u32) / cols;
        let x0 = (col * cell_w) as f32 * sx;
        let y0 = (row * cell_h) as f32 * sy;
        let rect = Rect::from_min_max(
            Vec2::new(x0, y0),
            Vec2::new(x0 + cell_w as f32 * sx, y0 + cell_h as f32 * sy),
        );
        let id_basis = sanitize_fragment(frame_name);
        let sprite_fragment = format!("{prefix}/{id_basis}.acaciadata");
        record_unique_fragment(seen_fragments, &sprite_fragment, frame_name, "sequence frames")?;
        emissions.push(SpriteEmission {
            id_basis,
            name: frame_name.clone(),
            rect,
            trim_rect: None,
            pivot: Vec2::splat(0.5),
            border: None,
            mesh: None,
            physics: None,
        });
    }

    let common = StoredSpriteCommon {
        pixels_per_unit: settings.pixels_per_unit * ((sx + sy) * 0.5),
        color_space: TextureColorSpace::Srgb,
        premultiplied: true,
        filter: first_page.filter,
        wrap: first_page.wrap,
        normal_map: None,
    };
    let atlas_fragment = format!("atlas/seq_{seq_idx}.acaciadata");
    let sprite_outputs = emit_sprite_outputs_with_prefix(
        ctx,
        tex_id,
        &atlas_fragment,
        &prefix,
        baked.width,
        baked.height,
        &emissions,
        &common,
    )?;

    for (idx, (frame_name, old_region)) in frame_regions.into_iter().enumerate() {
        if let Some(out) = sprite_outputs.get(idx) {
            sprite_ids_by_region.insert(frame_name.clone(), out.asset_id);
        }
        let normalized = SpineAtlasRegion {
            page_index: old_region.page_index,
            name: frame_name.clone(),
            x: ((idx as u32) % cols) * cell_w,
            y: ((idx as u32) / cols) * cell_h,
            width: cell_w,
            height: cell_h,
            offset_x: 0,
            offset_y: 0,
            original_width: cell_w,
            original_height: cell_h,
            degrees: 0,
            split: None,
            pad: None,
            index: -1,
        };
        if let Some(existing) = atlas
            .regions
            .iter_mut()
            .find(|r| r.name == frame_name || (r.name == path && r.index == old_region.index && r.index >= 0))
        {
            *existing = normalized;
        } else {
            atlas.regions.push(normalized);
        }
    }
    outputs.extend(sprite_outputs);
    Ok(())
}

fn attachment_sequence(attachment: &SpineAttachment) -> Option<(&str, SpineSequence)> {
    match attachment {
        SpineAttachment::Region { path, sequence, .. }
        | SpineAttachment::Mesh { path, sequence, .. }
        | SpineAttachment::LinkedMesh { path, sequence, .. } => sequence.map(|seq| (path.as_str(), seq)),
        _ => None,
    }
}

fn blit_untrimmed_unrotated_region(
    page: &DecodedAtlasPage,
    region: &SpineAtlasRegion,
    dst: &mut [u8],
    dst_stride_w: u32,
    cell_x: u32,
    cell_y: u32,
) {
    let orig_w = i64::from(region.original_width.max(region.width).max(1));
    let orig_h = i64::from(region.original_height.max(region.height).max(1));
    let w = i64::from(region.width);
    let h = i64::from(region.height);
    let rx = i64::from(region.x);
    let ry = i64::from(region.y);
    let top_offset = orig_h - h - i64::from(region.offset_y);
    let page_w = i64::from(page.width);
    let page_h = i64::from(page.height);

    for v in 0..h {
        for u in 0..w {
            let (sx, sy) = match region.degrees {
                90 => (rx + (h - 1 - v), ry + u),
                180 => (rx + (w - 1 - u), ry + (h - 1 - v)),
                270 => (rx + v, ry + (w - 1 - u)),
                _ => (rx + u, ry + v),
            };
            let local_x = i64::from(region.offset_x) + u;
            let local_y = top_offset + v;
            if local_x < 0 || local_y < 0 || local_x >= orig_w || local_y >= orig_h {
                continue;
            }
            let dx = i64::from(cell_x) + local_x;
            let dy = i64::from(cell_y) + local_y;
            if sx >= 0 && sy >= 0 && sx < page_w && sy < page_h && dx >= 0 && dy >= 0 {
                let s_off = ((sy as usize) * (page.width as usize) + (sx as usize)) * 4;
                let d_off = ((dy as usize) * (dst_stride_w as usize) + (dx as usize)) * 4;
                if s_off + 4 <= page.rgba.len() && d_off + 4 <= dst.len() {
                    let mut px = [
                        page.rgba[s_off],
                        page.rgba[s_off + 1],
                        page.rgba[s_off + 2],
                        page.rgba[s_off + 3],
                    ];
                    if !page.premultiplied_alpha {
                        let a = px[3] as f32 / 255.0;
                        px[0] = linear_to_srgb(srgb_to_linear(px[0]) * a);
                        px[1] = linear_to_srgb(srgb_to_linear(px[1]) * a);
                        px[2] = linear_to_srgb(srgb_to_linear(px[2]) * a);
                    }
                    dst[d_off..d_off + 4].copy_from_slice(&px);
                }
            }
        }
    }
}

fn record_unique_fragment(
    seen: &mut BTreeMap<String, String>,
    fragment: &str,
    raw_label: &str,
    kind: &str,
) -> Result<(), AssetRegistryError> {
    if let Some(prev) = seen.insert(fragment.to_owned(), raw_label.to_owned()) {
        return Err(AssetRegistryError::Import(format!(
            "Spine {kind} '{prev}' and '{raw_label}' collide on subasset fragment '{fragment}'"
        )));
    }
    Ok(())
}

fn sanitize_fragment(name: &str) -> String {
    let cleaned: String = name
        .trim()
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_') {
                ch
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() { "item".to_owned() } else { cleaned }
}

#[cfg(test)]
#[path = "tests/importer/mod.rs"]
mod tests;
