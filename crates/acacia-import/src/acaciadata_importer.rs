//! Typed `.acaciadata` importer.
//!
//! Most data assets are copied as TOML after reading their `type = "..."`
//! header into the registry. Runtime asset types that need baked cache formats
//! are converted here while keeping `.acaciadata` as the public authoring file.

use std::fs;
use std::path::Path;

#[cfg(feature = "acacia-animation")]
use acacia_animation::clip::{LoopMode as LoopMode3D, RootMotionTrack};
#[cfg(feature = "acacia-animation")]
use acacia_animation::{AnimationCurve, BoneTrack, InterpolationMode, Keyframe, MorphTrack};
#[cfg(any(feature = "acacia-animation", feature = "acacia-render2d"))]
use acacia_asset::{hash_bytes, ImportOutput};
use acacia_asset::{
    hash_file, read_acaciadata_type_header_v1, AssetRegistryError, ImportContext, ImportResult,
    Importer,
};
#[cfg(any(feature = "acacia-animation", feature = "acacia-render2d", test))]
use acacia_core::AssetId;
#[cfg(feature = "acacia-graph")]
use acacia_graph::GraphCompilerRegistry;
#[cfg(feature = "acacia-render2d")]
use acacia_render2d::{
    sprite_asset::{StoredAnimationClip2D, STORED_ANIMATION_CLIP_2D_SCHEMA_V1},
    LoopMode as LoopMode2D, PlaybackDirection,
};
#[cfg(feature = "acacia-animation")]
use glam::{Quat, Vec3};
#[cfg(any(feature = "acacia-animation", feature = "acacia-render2d"))]
use serde::Deserialize;

pub const ACACIADATA_IMPORTER_V1: &str = "v1";
#[cfg(feature = "acacia-render2d")]
const ANIMATION_CLIP_2D_SCHEMA_V1: &str = "acacia.animation_clip_2d.v1";
#[cfg(feature = "acacia-animation")]
const ANIMATION_CLIP_3D_SCHEMA_V1: &str = "acacia.animation_clip_3d.v1";

#[cfg(feature = "acacia-render2d")]
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnimationClip2DDocument {
    #[serde(rename = "type")]
    type_name: String,
    schema: String,
    #[serde(default, rename = "name")]
    _name: Option<String>,
    frame_duration: f32,
    loop_mode: LoopMode2D,
    #[serde(default)]
    direction: PlaybackDirection,
    frames: Vec<AnimationClip2DFrame>,
}

#[cfg(feature = "acacia-render2d")]
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnimationClip2DFrame {
    sprite: String,
    #[serde(default)]
    duration: Option<f32>,
}

#[cfg(feature = "acacia-animation")]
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
    loop_mode: LoopMode3D,
    #[serde(default)]
    skeleton: Option<AssetId>,
    #[serde(default)]
    tracks: Vec<AnimationClip3DBoneTrackDocument>,
    #[serde(default)]
    morph_tracks: Vec<AnimationClip3DMorphTrackDocument>,
    #[serde(default)]
    root_motion: Option<AnimationClip3DRootMotionDocument>,
}

#[cfg(feature = "acacia-animation")]
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnimationClip3DBoneTrackDocument {
    bone_index: u16,
    translations: AnimationCurveDocument<[f32; 3]>,
    rotations: AnimationCurveDocument<[f32; 4]>,
    scales: AnimationCurveDocument<[f32; 3]>,
}

#[cfg(feature = "acacia-animation")]
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnimationClip3DMorphTrackDocument {
    target_name: String,
    weights: AnimationCurveDocument<f32>,
}

#[cfg(feature = "acacia-animation")]
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnimationClip3DRootMotionDocument {
    translations: AnimationCurveDocument<[f32; 3]>,
    rotations: AnimationCurveDocument<[f32; 4]>,
}

#[cfg(feature = "acacia-animation")]
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnimationCurveDocument<T> {
    #[serde(default = "default_interpolation_linear")]
    interpolation: InterpolationMode,
    keyframes: Vec<AnimationKeyframeDocument<T>>,
}

#[cfg(feature = "acacia-animation")]
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnimationKeyframeDocument<T> {
    time: f32,
    value: T,
}

#[cfg(feature = "acacia-animation")]
fn default_loop_mode_once() -> LoopMode3D {
    LoopMode3D::Once
}

#[cfg(feature = "acacia-animation")]
fn default_interpolation_linear() -> InterpolationMode {
    InterpolationMode::Linear
}

#[cfg(feature = "acacia-animation")]
fn ensure_finite(value: f32, field: &str, source_path: &str) -> Result<f32, AssetRegistryError> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(AssetRegistryError::Import(format!(
            "{source_path} {field} must be finite"
        )))
    }
}

#[cfg(feature = "acacia-animation")]
fn vec3_from_array(
    value: [f32; 3],
    field: &str,
    source_path: &str,
) -> Result<Vec3, AssetRegistryError> {
    for (index, item) in value.iter().enumerate() {
        ensure_finite(*item, &format!("{field}[{index}]"), source_path)?;
    }
    Ok(Vec3::new(value[0], value[1], value[2]))
}

#[cfg(feature = "acacia-animation")]
fn quat_from_array(
    value: [f32; 4],
    field: &str,
    source_path: &str,
) -> Result<Quat, AssetRegistryError> {
    for (index, item) in value.iter().enumerate() {
        ensure_finite(*item, &format!("{field}[{index}]"), source_path)?;
    }
    let quat = Quat::from_xyzw(value[0], value[1], value[2], value[3]);
    if quat.length_squared() <= f32::EPSILON {
        return Err(AssetRegistryError::Import(format!(
            "{source_path} {field} must not be a zero quaternion"
        )));
    }
    Ok(quat.normalize())
}

#[cfg(feature = "acacia-animation")]
fn animation_curve_from_document<T, U>(
    curve: AnimationCurveDocument<T>,
    field: &str,
    source_path: &str,
    mut convert: impl FnMut(T, &str, &str) -> Result<U, AssetRegistryError>,
) -> Result<AnimationCurve<U>, AssetRegistryError>
where
    U: serde::Serialize,
{
    if curve.keyframes.is_empty() {
        return Err(AssetRegistryError::Import(format!(
            "{source_path} {field}.keyframes must contain at least one key"
        )));
    }

    let mut keyframes = Vec::with_capacity(curve.keyframes.len());
    for (index, keyframe) in curve.keyframes.into_iter().enumerate() {
        let key_field = format!("{field}.keyframes[{index}]");
        keyframes.push(Keyframe {
            time: ensure_finite(keyframe.time, &format!("{key_field}.time"), source_path)?,
            value: convert(keyframe.value, &format!("{key_field}.value"), source_path)?,
        });
    }
    Ok(AnimationCurve::new(keyframes, curve.interpolation))
}

#[cfg(feature = "acacia-animation")]
fn animation_curve_vec3_from_document(
    curve: AnimationCurveDocument<[f32; 3]>,
    field: &str,
    source_path: &str,
) -> Result<AnimationCurve<Vec3>, AssetRegistryError> {
    animation_curve_from_document(curve, field, source_path, vec3_from_array)
}

#[cfg(feature = "acacia-animation")]
fn animation_curve_quat_from_document(
    curve: AnimationCurveDocument<[f32; 4]>,
    field: &str,
    source_path: &str,
) -> Result<AnimationCurve<Quat>, AssetRegistryError> {
    animation_curve_from_document(curve, field, source_path, quat_from_array)
}

#[cfg(feature = "acacia-animation")]
fn animation_curve_f32_from_document(
    curve: AnimationCurveDocument<f32>,
    field: &str,
    source_path: &str,
) -> Result<AnimationCurve<f32>, AssetRegistryError> {
    animation_curve_from_document(curve, field, source_path, |value, field, source_path| {
        ensure_finite(value, field, source_path)
    })
}

pub struct AcaciaDataImporter {
    render2d_enabled: bool,
    animation_enabled: bool,
    /// Domain compilers used to bake authored `type = "Graph"` sources. `Graph`
    /// stays reserved even when this registry is empty: an unmatched domain
    /// fails with an explicit error rather than copying the topology through.
    #[cfg(feature = "acacia-graph")]
    graph_compilers: GraphCompilerRegistry,
}

impl AcaciaDataImporter {
    pub fn for_packages(render2d_enabled: bool, animation_enabled: bool) -> Self {
        Self {
            render2d_enabled,
            animation_enabled,
            #[cfg(feature = "acacia-graph")]
            graph_compilers: GraphCompilerRegistry::new(),
        }
    }

    /// Attach the domain compilers that bake authored `Graph` sources. The
    /// `.acaciadata` envelope always reserves `Graph`; supplying compilers here
    /// selects which domains can actually be compiled to runtime assets.
    #[cfg(feature = "acacia-graph")]
    pub fn with_graph_compilers(mut self, compilers: GraphCompilerRegistry) -> Self {
        self.graph_compilers = compilers;
        self
    }

    fn import_graph(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        #[cfg(feature = "acacia-graph")]
        {
            crate::acaciadata_graph::import_graph(ctx, &self.graph_compilers)
        }
        #[cfg(not(feature = "acacia-graph"))]
        {
            unsupported_typed_acaciadata(ctx, "Graph", "acacia-graph")
        }
    }

    fn import_animation_clip_2d(
        &self,
        ctx: &mut ImportContext,
    ) -> Result<ImportResult, AssetRegistryError> {
        if !self.render2d_enabled {
            return unsupported_typed_acaciadata(ctx, "AnimationClip2D", "acacia-render2d");
        }
        #[cfg(feature = "acacia-render2d")]
        {
            import_animation_clip_2d(ctx)
        }
        #[cfg(not(feature = "acacia-render2d"))]
        {
            unsupported_typed_acaciadata(ctx, "AnimationClip2D", "acacia-render2d")
        }
    }

    fn import_animation_clip_3d(
        &self,
        ctx: &mut ImportContext,
    ) -> Result<ImportResult, AssetRegistryError> {
        if !self.animation_enabled {
            return unsupported_typed_acaciadata(ctx, "AnimationClip3D", "acacia-animation");
        }
        #[cfg(feature = "acacia-animation")]
        {
            import_animation_clip_3d(ctx)
        }
        #[cfg(not(feature = "acacia-animation"))]
        {
            unsupported_typed_acaciadata(ctx, "AnimationClip3D", "acacia-animation")
        }
    }
}

impl Default for AcaciaDataImporter {
    fn default() -> Self {
        Self::for_packages(
            cfg!(feature = "acacia-render2d"),
            cfg!(feature = "acacia-animation"),
        )
    }
}

impl Importer for AcaciaDataImporter {
    fn id(&self) -> &'static str {
        "acaciadata"
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }

    fn version(&self) -> &'static str {
        ACACIADATA_IMPORTER_V1
    }

    fn fingerprint_salt(&self, source: &Path) -> Result<String, AssetRegistryError> {
        // The default salt is the importer version. A `Graph` source additionally
        // selects a domain compiler, so its salt folds in the authored domain and
        // that compiler's version — a compiler bump then invalidates an otherwise
        // unchanged source. Other typed envelopes are fully described by the
        // importer version and their type discriminator.
        let type_name =
            read_acaciadata_type_header_v1(source).unwrap_or_else(|_| "TextAsset".to_owned());
        let selected = match type_name.as_str() {
            #[cfg(feature = "acacia-graph")]
            "Graph" => format!(
                "handler:Graph:{}",
                crate::acaciadata_graph::graph_fingerprint_salt(&self.graph_compilers, source)?
            ),
            other => format!("type:{other}"),
        };
        Ok(format!("{ACACIADATA_IMPORTER_V1}|{selected}"))
    }

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        let source = Path::new(&ctx.source_path);
        match read_acaciadata_type_header_v1(source)?.as_str() {
            "AnimationClip2D" => self.import_animation_clip_2d(ctx),
            "AnimationClip3D" => self.import_animation_clip_3d(ctx),
            "Graph" => self.import_graph(ctx),
            type_name => copy_typed_acaciadata(ctx, type_name.to_string()),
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

fn unsupported_typed_acaciadata(
    ctx: &ImportContext,
    type_name: &str,
    package: &str,
) -> Result<ImportResult, AssetRegistryError> {
    Err(AssetRegistryError::Import(format!(
        "{} requires engine package {package} to import {type_name}",
        ctx.source_path
    )))
}

#[cfg(feature = "acacia-render2d")]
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
    if file.schema != ANIMATION_CLIP_2D_SCHEMA_V1 {
        return Err(AssetRegistryError::Import(format!(
            "{} schema must be {ANIMATION_CLIP_2D_SCHEMA_V1}",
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
        frame_durations.push(duration);
    }

    let stored = StoredAnimationClip2D {
        schema: STORED_ANIMATION_CLIP_2D_SCHEMA_V1,
        frames: frame_ids,
        frame_durations,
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

#[cfg(feature = "acacia-animation")]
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
    if file.schema != ANIMATION_CLIP_3D_SCHEMA_V1 {
        return Err(AssetRegistryError::Import(format!(
            "{} schema must be {ANIMATION_CLIP_3D_SCHEMA_V1}",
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
    for (index, track) in file.tracks.into_iter().enumerate() {
        let prefix = format!("tracks[{index}]");
        clip.tracks.push(BoneTrack {
            bone_index: track.bone_index,
            translations: animation_curve_vec3_from_document(
                track.translations,
                &format!("{prefix}.translations"),
                &ctx.source_path,
            )?,
            rotations: animation_curve_quat_from_document(
                track.rotations,
                &format!("{prefix}.rotations"),
                &ctx.source_path,
            )?,
            scales: animation_curve_vec3_from_document(
                track.scales,
                &format!("{prefix}.scales"),
                &ctx.source_path,
            )?,
        });
    }
    for (index, track) in file.morph_tracks.into_iter().enumerate() {
        let prefix = format!("morph_tracks[{index}]");
        if track.target_name.trim().is_empty() {
            return Err(AssetRegistryError::Import(format!(
                "{} {prefix}.target_name must not be empty",
                ctx.source_path
            )));
        }
        clip.morph_tracks.push(MorphTrack {
            target_name: track.target_name,
            weights: animation_curve_f32_from_document(
                track.weights,
                &format!("{prefix}.weights"),
                &ctx.source_path,
            )?,
        });
    }
    if let Some(root_motion) = file.root_motion {
        clip.root_motion = Some(RootMotionTrack {
            translations: animation_curve_vec3_from_document(
                root_motion.translations,
                "root_motion.translations",
                &ctx.source_path,
            )?,
            rotations: animation_curve_quat_from_document(
                root_motion.rotations,
                "root_motion.rotations",
                &ctx.source_path,
            )?,
        });
    }
    let bytes = bincode::serialize(&clip).map_err(|err| {
        AssetRegistryError::Import(format!("failed to encode AnimationClip3D: {err}"))
    })?;
    let dependencies = std::mem::take(&mut ctx.dependencies);
    write_single_output(ctx, "AnimationClip3D", "animclip", &bytes, dependencies)
}

#[cfg(any(feature = "acacia-animation", feature = "acacia-render2d"))]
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn importer_rejects_untyped_acaciadata() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("untyped.acaciadata");
        fs::write(&source, "value = 1\n").unwrap();
        let mut context = ImportContext::new(
            AssetId::new(),
            source.to_string_lossy().to_string(),
            dir.path().join("cache").to_string_lossy().to_string(),
        );

        let error = match AcaciaDataImporter::default().import(&mut context) {
            Err(error) => error,
            Ok(_) => panic!("untyped .acaciadata must be rejected"),
        };

        assert!(error
            .to_string()
            .contains("V1 .acaciadata envelope requires a nonempty top-level string `type`"));
    }

    #[test]
    fn importer_requires_enabled_packages_for_specialized_clips() {
        let dir = tempfile::tempdir().unwrap();
        let importer = AcaciaDataImporter::for_packages(false, false);
        for (type_name, package) in [
            ("AnimationClip2D", "acacia-render2d"),
            ("AnimationClip3D", "acacia-animation"),
        ] {
            let source = dir.path().join(format!("{type_name}.acaciadata"));
            fs::write(&source, format!("type = \"{type_name}\"\n")).unwrap();
            let mut context = ImportContext::new(
                AssetId::new(),
                source.to_string_lossy().to_string(),
                dir.path().join("cache").to_string_lossy().to_string(),
            );

            let error = importer
                .import(&mut context)
                .err()
                .expect("disabled clip packages must reject the import");
            assert!(error.to_string().contains(package), "{error}");
        }
    }

    #[test]
    fn importer_keeps_generic_typed_data_available_without_optional_packages() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("material.acaciadata");
        let contents = "type = \"MaterialAsset\"\n";
        fs::write(&source, contents).unwrap();
        let mut context = ImportContext::new(
            AssetId::new(),
            source.to_string_lossy().to_string(),
            dir.path().join("cache").to_string_lossy().to_string(),
        );

        let result = AcaciaDataImporter::for_packages(false, false)
            .import(&mut context)
            .expect("generic typed data must not require an optional package");

        assert_eq!(result.outputs.len(), 1);
        assert_eq!(result.outputs[0].type_name, "MaterialAsset");
        assert_eq!(fs::read_to_string(&result.output_path).unwrap(), contents);
    }

    /// `Graph` is an authoring type: without the `acacia-graph` package it must
    /// still be reserved and refuse to copy the topology through as a runtime
    /// asset.
    #[test]
    #[cfg(not(feature = "acacia-graph"))]
    fn graph_remains_reserved_when_package_support_is_not_compiled() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("graph.acaciadata");
        fs::write(&source, b"type = \"Graph\"\nschema = \"acacia.graph.v1\"\n").unwrap();
        let mut context = ImportContext::new(
            AssetId::new(),
            source.to_string_lossy().to_string(),
            dir.path().join("cache").to_string_lossy().to_string(),
        );

        let error = AcaciaDataImporter::default()
            .import(&mut context)
            .err()
            .expect("Graph source must never copy through")
            .to_string();
        assert!(
            error.contains("requires engine package acacia-graph"),
            "{error}"
        );
        assert!(!Path::new(&context.cache_path(context.asset_id)).exists());
    }
}
