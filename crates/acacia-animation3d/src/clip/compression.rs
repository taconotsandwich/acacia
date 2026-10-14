use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{AnimationClip3D, ClipTracks};
#[cfg(any(feature = "authoring", test))]
use super::{BoneTrack, ClipTrackStorage, RootMotionTrack};
use crate::curve::CurveCompressionError;
#[cfg(any(feature = "authoring", test))]
use crate::curve::{AnimationCurve, CurveValue};
#[cfg(any(feature = "authoring", test))]
use crate::morph::MorphTrack;

mod overrides;
pub use overrides::MorphTrackKey;

/// Absolute local-space vector error; rotation uses radians. Zero is lossless.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TransformErrorBounds {
    pub translation: f32,
    pub rotation_radians: f32,
    pub scale: f32,
}

impl Default for TransformErrorBounds {
    fn default() -> Self {
        Self {
            translation: 0.001,
            rotation_radians: 0.001,
            scale: 0.0001,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RootMotionErrorBounds {
    pub translation: f32,
    pub rotation_radians: f32,
}

impl Default for RootMotionErrorBounds {
    fn default() -> Self {
        Self {
            translation: 0.0001,
            rotation_radians: 0.0001,
        }
    }
}

/// Authored compression policy. Overrides name their tracks by skeleton bone
/// name; [`ClipCompressionSettings::resolve`] binds them to one skeleton.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ClipCompressionSettings {
    pub default_transform: TransformErrorBounds,
    pub default_morph: f32,
    pub root_motion: RootMotionErrorBounds,
    pub bone_tracks: BTreeMap<String, TransformErrorBounds>,
    pub morph_tracks: BTreeMap<MorphTrackKey, f32>,
}

impl Default for ClipCompressionSettings {
    fn default() -> Self {
        Self {
            default_transform: TransformErrorBounds::default(),
            default_morph: 0.0001,
            root_motion: RootMotionErrorBounds::default(),
            bone_tracks: BTreeMap::new(),
            morph_tracks: BTreeMap::new(),
        }
    }
}

impl ClipCompressionSettings {
    pub fn lossless() -> Self {
        Self {
            default_transform: TransformErrorBounds {
                translation: 0.0,
                rotation_radians: 0.0,
                scale: 0.0,
            },
            default_morph: 0.0,
            root_motion: RootMotionErrorBounds {
                translation: 0.0,
                rotation_radians: 0.0,
            },
            bone_tracks: BTreeMap::new(),
            morph_tracks: BTreeMap::new(),
        }
    }

    pub fn validate(&self) -> Result<(), ClipCompressionError> {
        let transform =
            |path: &str, bounds: TransformErrorBounds| -> Result<(), ClipCompressionError> {
                limit(&format!("{path}.translation"), bounds.translation)?;
                limit(&format!("{path}.rotation_radians"), bounds.rotation_radians)?;
                limit(&format!("{path}.scale"), bounds.scale)
            };
        transform("default_transform", self.default_transform)?;
        limit("default_morph", self.default_morph)?;
        limit("root_motion.translation", self.root_motion.translation)?;
        limit(
            "root_motion.rotation_radians",
            self.root_motion.rotation_radians,
        )?;
        for (bone, bounds) in &self.bone_tracks {
            transform(&format!("bone_tracks[\"{bone}\"]"), *bounds)?;
        }
        for (key, value) in &self.morph_tracks {
            limit(&format!("morph_tracks[\"{key}\"]"), *value)?;
        }
        Ok(())
    }
}

/// Compression policy bound to one skeleton: bone overrides by bone index and
/// morph overrides by runtime track name, each keeping its authored key for
/// diagnostics. The default applies the default limits without overrides.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedClipCompression {
    default_transform: TransformErrorBounds,
    default_morph: f32,
    root_motion: RootMotionErrorBounds,
    bone_tracks: BTreeMap<u16, (String, TransformErrorBounds)>,
    morph_tracks: BTreeMap<String, (MorphTrackKey, f32)>,
}

impl Default for ResolvedClipCompression {
    fn default() -> Self {
        Self::without_overrides(&ClipCompressionSettings::default())
    }
}

impl ResolvedClipCompression {
    fn without_overrides(settings: &ClipCompressionSettings) -> Self {
        Self {
            default_transform: settings.default_transform,
            default_morph: settings.default_morph,
            root_motion: settings.root_motion,
            bone_tracks: BTreeMap::new(),
            morph_tracks: BTreeMap::new(),
        }
    }

    /// Reject the first override whose track is absent, naming it as authored.
    pub fn require_tracks(
        &self,
        has_bone: impl Fn(u16) -> bool,
        has_morph: impl Fn(&str) -> bool,
    ) -> Result<(), ClipCompressionError> {
        for (bone, (name, _)) in &self.bone_tracks {
            if !has_bone(*bone) {
                return Err(ClipCompressionError::UnknownTrack(format!(
                    "bone \"{name}\""
                )));
            }
        }
        for (track, (key, _)) in &self.morph_tracks {
            if !has_morph(track) {
                return Err(ClipCompressionError::UnknownTrack(format!(
                    "morph \"{key}\""
                )));
            }
        }
        Ok(())
    }

    /// Only the overrides whose tracks `tracks` animates, so one policy can
    /// cover clips that each animate a subset of the overridden tracks.
    pub fn for_tracks(&self, tracks: &ClipTracks) -> Self {
        let mut selected = self.clone();
        selected
            .bone_tracks
            .retain(|bone, _| tracks.bones.iter().any(|track| track.bone_index == *bone));
        selected
            .morph_tracks
            .retain(|name, _| tracks.morphs.iter().any(|track| track.target_name == *name));
        selected
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ClipCompressionError {
    #[error(transparent)]
    Stream(#[from] super::ClipStreamError),
    #[error("invalid clip compression setting {0}: error limit must be finite and nonnegative")]
    InvalidLimit(String),
    #[error(
        "invalid morph compression key \"{0}\": expected `target` or `bone/target`, where `\\` escapes `/` and `\\` inside a name"
    )]
    InvalidMorphKey(String),
    #[error(
        "clip compression setting {setting} names bone \"{bone}\", which the skeleton does not have"
    )]
    UnknownBone { setting: String, bone: String },
    #[error(
        "clip compression setting {setting} names bone \"{bone}\", which the skeleton has more than once"
    )]
    AmbiguousBone { setting: String, bone: String },
    #[error("clip compression setting refers to absent track {0}")]
    UnknownTrack(String),
    #[error("animation track {track}: {source}")]
    Curve {
        track: String,
        source: CurveCompressionError,
    },
}

fn limit(path: &str, value: f32) -> Result<(), ClipCompressionError> {
    if value.is_finite() && value >= 0.0 {
        Ok(())
    } else {
        Err(ClipCompressionError::InvalidLimit(path.into()))
    }
}

#[cfg(any(feature = "authoring", test))]
fn curve<T: CurveValue>(
    source: &AnimationCurve<T>,
    error: f32,
    path: String,
) -> Result<AnimationCurve<T>, ClipCompressionError> {
    source
        .compressed(error)
        .map_err(|source| ClipCompressionError::Curve {
            track: path,
            source,
        })
}

impl AnimationClip3D {
    /// Bake a lossless authored clip into the same runtime clip type. Metadata,
    /// absent channels, and event times are preserved; source data is immutable.
    #[cfg(any(feature = "authoring", test))]
    pub fn compressed(
        &self,
        settings: &ResolvedClipCompression,
    ) -> Result<Self, ClipCompressionError> {
        self.validate_tracks()?;
        let source = self.tracks.resident()?;
        settings.require_tracks(
            |bone| source.bones.iter().any(|track| track.bone_index == bone),
            |name| source.morphs.iter().any(|track| track.target_name == name),
        )?;
        let tracks = source
            .bones
            .iter()
            .map(|track| {
                let bone = track.bone_index;
                let bounds = settings
                    .bone_tracks
                    .get(&bone)
                    .map_or(settings.default_transform, |(_, bounds)| *bounds);
                Ok(BoneTrack {
                    bone_index: bone,
                    translations: curve(
                        &track.translations,
                        bounds.translation,
                        format!("bone[{bone}].translations"),
                    )?,
                    rotations: curve(
                        &track.rotations,
                        bounds.rotation_radians,
                        format!("bone[{bone}].rotations"),
                    )?,
                    scales: curve(&track.scales, bounds.scale, format!("bone[{bone}].scales"))?,
                })
            })
            .collect::<Result<Vec<_>, ClipCompressionError>>()?;
        let morph_tracks = source
            .morphs
            .iter()
            .map(|track| {
                Ok(MorphTrack {
                    target_name: track.target_name.clone(),
                    weights: curve(
                        &track.weights,
                        settings
                            .morph_tracks
                            .get(&track.target_name)
                            .map_or(settings.default_morph, |(_, limit)| *limit),
                        format!("morph[{:?}].weights", track.target_name),
                    )?,
                })
            })
            .collect::<Result<Vec<_>, ClipCompressionError>>()?;
        let root_motion = self
            .root_motion
            .as_ref()
            .map(|root| -> Result<_, ClipCompressionError> {
                Ok(RootMotionTrack {
                    translations: curve(
                        &root.translations,
                        settings.root_motion.translation,
                        "root_motion.translations".into(),
                    )?,
                    rotations: curve(
                        &root.rotations,
                        settings.root_motion.rotation_radians,
                        "root_motion.rotations".into(),
                    )?,
                })
            })
            .transpose()?;
        Ok(Self {
            magic: self.magic,
            version: self.version,
            skeleton_id: self.skeleton_id,
            duration: self.duration,
            sample_rate: self.sample_rate,
            tracks: ClipTrackStorage::Resident(ClipTracks {
                bones: tracks,
                morphs: morph_tracks,
            }),
            root_motion,
            tags: self.tags.clone(),
            sync_markers: self.sync_markers.clone(),
            additive: self.additive.clone(),
            loop_mode: self.loop_mode,
        })
    }
}
