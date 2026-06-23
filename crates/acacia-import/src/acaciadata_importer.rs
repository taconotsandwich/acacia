//! Typed `.acaciadata` importer.
//!
//! Most data assets are copied as TOML after reading their `type = "..."`
//! header into the registry. Runtime asset types that need baked cache formats
//! are converted here while keeping `.acaciadata` as the public authoring file.

use std::fs;
use std::path::Path;

use acacia_asset::{
    hash_bytes, hash_file, read_acaciadata_type_header, AssetRegistryError, ImportContext,
    ImportOutput, ImportResult, Importer,
};
use acacia_core::AssetId;
use acacia_sprite::sprite_asset::StoredAnimationClip2D;
use acacia_sprite::{LoopMode, PlaybackDirection};
use serde::Deserialize;

pub const ACACIADATA_IMPORTER_VERSION: &str = "1";
const ANIMATION_CLIP_2D_SCHEMA: &str = "acacia.animation_clip_2d.v1";
const ANIMATION_CLIP_3D_SCHEMA: &str = "acacia.animation_clip_3d.v1";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnimationClip2DDocument {
    #[serde(rename = "type")]
    type_name: String,
    schema: String,
    #[serde(default, rename = "name")]
    _name: Option<String>,
    frame_duration: f32,
    loop_mode: LoopMode,
    #[serde(default)]
    direction: PlaybackDirection,
    frames: Vec<AnimationClip2DFrame>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnimationClip2DFrame {
    sprite: String,
    #[serde(default)]
    duration: Option<f32>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnimationClip3DDocument {
    #[serde(rename = "type")]
    type_name: String,
    schema: String,
    #[serde(default, rename = "name")]
    _name: Option<String>,
    duration: f32,
    sample_rate: f32,
    #[serde(default = "default_loop_mode_once")]
    loop_mode: LoopMode,
    #[serde(default)]
    skeleton: Option<AssetId>,
}

fn default_loop_mode_once() -> LoopMode {
    LoopMode::Once
}

pub struct AcaciaDataImporter;

impl Importer for AcaciaDataImporter {
    fn id(&self) -> &'static str {
        "acaciadata"
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }

    fn version(&self) -> &'static str {
        ACACIADATA_IMPORTER_VERSION
    }

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        let source = Path::new(&ctx.source_path);
        match read_acaciadata_type_header(source).as_deref() {
            Some("AnimationClip2D") => import_animation_clip_2d(ctx),
            Some("AnimationClip3D") => import_animation_clip_3d(ctx),
            Some(type_name) => copy_typed_acaciadata(ctx, type_name.to_string()),
            None => copy_typed_acaciadata(ctx, "TextAsset".to_string()),
        }
    }
}

fn copy_typed_acaciadata(
    ctx: &mut ImportContext,
    type_name: String,
) -> Result<ImportResult, AssetRegistryError> {
    let source = Path::new(&ctx.source_path);
    let output_path_str = ctx.cache_path(ctx.asset_id);
    let output_path = Path::new(&output_path_str).to_path_buf();
    if let Some(parent) = output_path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::copy(source, &output_path)?;
    let output_hash = hash_file(&output_path)?;
    Ok(ImportResult::single(
        ctx.asset_id,
        type_name,
        output_path.to_string_lossy().to_string(),
        output_hash,
        std::mem::take(&mut ctx.dependencies),
    ))
}

fn import_animation_clip_2d(ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
    let text = fs::read_to_string(&ctx.source_path)?;
    let file: AnimationClip2DDocument = toml::from_str(&text).map_err(|err| {
        AssetRegistryError::Import(format!("failed to parse '{}': {err}", ctx.source_path))
    })?;
    if file.type_name != "AnimationClip2D" {
        return Err(AssetRegistryError::Import(format!(
            "{} type must be AnimationClip2D",
            ctx.source_path
        )));
    }
    if file.schema != ANIMATION_CLIP_2D_SCHEMA {
        return Err(AssetRegistryError::Import(format!(
            "{} schema must be {ANIMATION_CLIP_2D_SCHEMA}",
            ctx.source_path
        )));
    }
    if file.frames.is_empty() {
        return Err(AssetRegistryError::Import(format!(
            "{} contains no [[frames]] entries",
            ctx.source_path
        )));
    }
    if !(file.frame_duration.is_finite() && file.frame_duration > 0.0) {
        return Err(AssetRegistryError::Import(format!(
            "{} frame_duration must be finite and > 0",
            ctx.source_path
        )));
    }

    let mut frame_ids = Vec::with_capacity(file.frames.len());
    let mut frame_durations = Vec::with_capacity(file.frames.len());
    let mut has_custom_durations = false;
    for frame in &file.frames {
        let id = ctx.resolve_asset_reference(&frame.sprite).ok_or_else(|| {
            AssetRegistryError::Import(format!(
                "{} could not resolve frame reference '{}'",
                ctx.source_path, frame.sprite
            ))
        })?;
        ctx.dependencies.push(id);
        frame_ids.push(id);
        let duration = frame.duration.unwrap_or(file.frame_duration);
        if !(duration.is_finite() && duration > 0.0) {
            return Err(AssetRegistryError::Import(format!(
                "{} frame duration must be finite and > 0",
                ctx.source_path
            )));
        }
        if frame.duration.is_some() {
            has_custom_durations = true;
        }
        frame_durations.push(duration);
    }

    let stored = StoredAnimationClip2D {
        frames: frame_ids,
        frame_duration: file.frame_duration,
        frame_durations: has_custom_durations.then_some(frame_durations),
        loop_mode: file.loop_mode,
        direction: file.direction,
    };

    let toml_str = toml::to_string(&stored).map_err(|err| {
        AssetRegistryError::Import(format!("failed to serialize AnimationClip2D: {err}"))
    })?;
    let dependencies = std::mem::take(&mut ctx.dependencies);
    write_single_output(
        ctx,
        "AnimationClip2D",
        "sprite-anim",
        toml_str.as_bytes(),
        dependencies,
    )
}

fn import_animation_clip_3d(ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
    let text = fs::read_to_string(&ctx.source_path)?;
    let file: AnimationClip3DDocument = toml::from_str(&text).map_err(|err| {
        AssetRegistryError::Import(format!("failed to parse '{}': {err}", ctx.source_path))
    })?;
    if file.type_name != "AnimationClip3D" {
        return Err(AssetRegistryError::Import(format!(
            "{} type must be AnimationClip3D",
            ctx.source_path
        )));
    }
    if file.schema != ANIMATION_CLIP_3D_SCHEMA {
        return Err(AssetRegistryError::Import(format!(
            "{} schema must be {ANIMATION_CLIP_3D_SCHEMA}",
            ctx.source_path
        )));
    }
    if !(file.duration.is_finite() && file.duration >= 0.0) {
        return Err(AssetRegistryError::Import(format!(
            "{} duration must be finite and >= 0",
            ctx.source_path
        )));
    }
    if !(file.sample_rate.is_finite() && file.sample_rate > 0.0) {
        return Err(AssetRegistryError::Import(format!(
            "{} sample_rate must be finite and > 0",
            ctx.source_path
        )));
    }

    let mut clip = acacia_animation::AnimationClip3D::new(
        file.skeleton.unwrap_or(AssetId::NIL),
        file.duration,
        file.sample_rate,
    );
    clip.loop_mode = file.loop_mode;
    let bytes = bincode::serialize(&clip).map_err(|err| {
        AssetRegistryError::Import(format!("failed to encode AnimationClip3D: {err}"))
    })?;
    let dependencies = std::mem::take(&mut ctx.dependencies);
    write_single_output(ctx, "AnimationClip3D", "animclip", &bytes, dependencies)
}

fn write_single_output(
    ctx: &ImportContext,
    type_name: &str,
    extension: &str,
    bytes: &[u8],
    dependencies: Vec<AssetId>,
) -> Result<ImportResult, AssetRegistryError> {
    let cache_bin = ctx.cache_path(ctx.asset_id);
    let cache_bin_path = Path::new(&cache_bin);
    let cache_parent = cache_bin_path.parent().ok_or_else(|| {
        AssetRegistryError::Import("acaciadata cache path has no parent".to_string())
    })?;
    fs::create_dir_all(cache_parent)?;
    let output_path = cache_parent.join(format!("{}.{}", ctx.asset_id, extension));
    fs::write(&output_path, bytes)?;
    let output_hash = hash_bytes(bytes);
    Ok(ImportResult {
        output_path: output_path.to_string_lossy().to_string(),
        output_hash: output_hash.clone(),
        dependencies: dependencies.clone(),
        outputs: vec![ImportOutput {
            asset_id: ctx.asset_id,
            subasset: None,
            type_name: type_name.to_string(),
            output_path: output_path.to_string_lossy().to_string(),
            output_hash,
            dependencies,
        }],
    })
}
