use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{AnimationClip3D, BoneTrack, ClipTrackStorage, ClipTracks, RootMotionTrack};
use crate::curve::{AnimationCurve, CurveCompressionError, CurveValue};
use crate::morph::MorphTrack;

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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ClipCompressionSettings {
    pub default_transform: TransformErrorBounds,
    pub default_morph: f32,
    pub root_motion: RootMotionErrorBounds,
    #[serde(with = "bone_settings_serde")]
    pub bone_tracks: BTreeMap<u16, TransformErrorBounds>,
    pub morph_tracks: BTreeMap<String, f32>,
}

mod bone_settings_serde {
    use super::*;

    pub(super) fn serialize<S: serde::Serializer>(
        values: &BTreeMap<u16, TransformErrorBounds>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(Some(values.len()))?;
        for (bone, bounds) in values {
            map.serialize_entry(&bone.to_string(), bounds)?;
        }
        map.end()
    }

    pub(super) fn deserialize<'de, D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> Result<BTreeMap<u16, TransformErrorBounds>, D::Error> {
        let values = BTreeMap::<String, TransformErrorBounds>::deserialize(deserializer)?;
        values
            .into_iter()
            .map(|(key, bounds)| {
                let bone = key.parse::<u16>().map_err(serde::de::Error::custom)?;
                if bone.to_string() != key {
                    return Err(serde::de::Error::custom(
                        "bone override keys must be canonical u16 indices",
                    ));
                }
                Ok((bone, bounds))
            })
            .collect()
    }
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
            transform(&format!("bone_tracks[{bone}]"), *bounds)?;
        }
        for (name, value) in &self.morph_tracks {
            limit(&format!("morph_tracks[{name:?}]"), *value)?;
        }
        Ok(())
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ClipCompressionError {
    #[error(transparent)]
    Stream(#[from] super::ClipStreamError),
    #[error("invalid clip compression setting {0}: error limit must be finite and nonnegative")]
    InvalidLimit(String),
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
    pub fn compressed(
        &self,
        settings: &ClipCompressionSettings,
    ) -> Result<Self, ClipCompressionError> {
        settings.validate()?;
        self.validate_tracks()?;
        let source = self.tracks.resident()?;
        for bone in settings.bone_tracks.keys() {
            if !source.bones.iter().any(|track| track.bone_index == *bone) {
                return Err(ClipCompressionError::UnknownTrack(format!("bone {bone}")));
            }
        }
        for name in settings.morph_tracks.keys() {
            if !source.morphs.iter().any(|track| &track.target_name == name) {
                return Err(ClipCompressionError::UnknownTrack(format!(
                    "morph {name:?}"
                )));
            }
        }
        let tracks = source
            .bones
            .iter()
            .map(|track| {
                let bone = track.bone_index;
                let bounds = settings
                    .bone_tracks
                    .get(&bone)
                    .copied()
                    .unwrap_or(settings.default_transform);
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
                            .copied()
                            .unwrap_or(settings.default_morph),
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
