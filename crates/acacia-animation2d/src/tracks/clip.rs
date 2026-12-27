//! Immutable `AnimationClip2D` asset, Spine 4.2 2D skeletal timeline catalog,
//! property identifiers, and structural validation.

use std::fmt;

use acacia_animation_core::engine::{animation_tag_end_time, animation_tag_start_time};
use acacia_animation_core::{AnimationTag, SyncMarker};
use acacia_core::{Asset, AssetId, Resource};
use acacia_curve::engine::CubicSegment;
use acacia_curve::{MAX_CURVE_KEYS, find_segment_by, step_index_by};
use glam::Vec2;
use serde::{Deserialize, Serialize};

use crate::skeleton::{BoneInheritMode, MAX_ATTACHMENT_VERTICES_2D, MAX_BONES_2D, MAX_CONSTRAINTS_2D, MAX_SLOTS_2D};

use super::curve::{
    Curve2D, CurveSegment2D, ScalarCurveSegment2D, SteppedCurve2D, evaluate_bezier_2d, validate_bezier_handles_2d,
};

pub const ANIMATION_CLIP_2D_FORMAT_VERSION: u32 = 0;
pub const MAX_CLIP_TIMELINES_2D: usize = 16_384;
pub const MAX_CLIP_TAGS_2D: usize = 4_096;
pub const MAX_CLIP_SYNC_MARKERS_2D: usize = 1_024;

/// Compact allocation-free identifier of a logical skeleton property driven by a [`Timeline2D`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PropertyId2D(pub u64);

impl PropertyId2D {
    pub const fn new(kind: u8, index: u16, sub: u16) -> Self {
        Self(((kind as u64) << 48) | ((sub as u64) << 16) | (index as u64))
    }
}

pub(crate) mod prop_kind {
    pub const BONE_ROTATE: u8 = 1;
    pub const BONE_TRANSLATE_X: u8 = 2;
    pub const BONE_TRANSLATE_Y: u8 = 3;
    pub const BONE_SCALE_X: u8 = 4;
    pub const BONE_SCALE_Y: u8 = 5;
    pub const BONE_SHEAR_X: u8 = 6;
    pub const BONE_SHEAR_Y: u8 = 7;
    pub const BONE_INHERIT: u8 = 8;
    pub const SLOT_ATTACHMENT: u8 = 9;
    pub const SLOT_RGB: u8 = 10;
    pub const SLOT_ALPHA: u8 = 11;
    pub const SLOT_DARK_RGB: u8 = 12;
    pub const SLOT_DEFORM: u8 = 13;
    pub const SLOT_SEQUENCE: u8 = 14;
    pub const DRAW_ORDER: u8 = 15;
    pub const IK_CONSTRAINT: u8 = 16;
    pub const TRANSFORM_CONSTRAINT: u8 = 17;
    pub const PATH_POSITION: u8 = 18;
    pub const PATH_SPACING: u8 = 19;
    pub const PATH_MIX: u8 = 20;
    pub const PHYSICS_CHANNEL: u8 = 21;
}

/// Playback mode of a `Region` or `Mesh` attachment's `sequence_frames` strip.
#[repr(u8)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SequenceMode2D {
    #[default]
    Hold = 0,
    Once = 1,
    Loop = 2,
    PingPong = 3,
    OnceReverse = 4,
    LoopReverse = 5,
    PingPongReverse = 6,
}

/// Evaluates the active `0..frame_count` sequence index at `time >= key_time`.
pub fn evaluate_sequence_frame(
    mode: SequenceMode2D,
    start_index: u32,
    delay: f32,
    key_time: f32,
    time: f32,
    frame_count: usize,
) -> Option<u32> {
    if frame_count == 0 {
        return None;
    }
    let start = start_index as usize;
    if mode == SequenceMode2D::Hold {
        return Some(start.min(frame_count - 1) as u32);
    }
    let step = if delay.is_finite() && delay > 0.0 && time > key_time {
        ((time - key_time) / delay).floor() as usize
    } else {
        0
    };
    let idx = match mode {
        SequenceMode2D::Hold => start.min(frame_count - 1),
        SequenceMode2D::Once => start.saturating_add(step).min(frame_count - 1),
        SequenceMode2D::OnceReverse => (frame_count - 1).saturating_sub(start).saturating_sub(step),
        SequenceMode2D::Loop => start.wrapping_add(step) % frame_count,
        SequenceMode2D::LoopReverse => frame_count - 1 - (start.wrapping_add(step) % frame_count),
        SequenceMode2D::PingPong => {
            if frame_count == 1 {
                0
            } else {
                let cycle = 2 * frame_count - 2;
                let pos = start.wrapping_add(step) % cycle;
                if pos < frame_count { pos } else { cycle - pos }
            }
        }
        SequenceMode2D::PingPongReverse => {
            if frame_count == 1 {
                0
            } else {
                let cycle = 2 * frame_count - 2;
                let pos = start.wrapping_add(step) % cycle;
                let fwd = if pos < frame_count { pos } else { cycle - pos };
                frame_count - 1 - fwd
            }
        }
    };
    Some(idx as u32)
}

/// Scalar channel of a [`PhysicsConstraintTimeline2D`].
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PhysicsChannel2D {
    Inertia = 0,
    Strength = 1,
    Damping = 2,
    Wind = 3,
    Gravity = 4,
    Mix = 5,
    Mass = 6,
}

/// One keyframe of a [`SequenceTimeline2D`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SequenceKeyValue2D {
    pub mode: SequenceMode2D,
    pub index: u32,
    pub delay: f32,
}

/// Stepped frame-sequence timeline targeting an attachment's `sequence_frames`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SequenceTimeline2D {
    pub slot: u16,
    pub attachment: String,
    pub default_delay: f32,
    pub curve: SteppedCurve2D<SequenceKeyValue2D>,
}

/// One sparse free-form deformation (FFD) keyframe on a [`DeformTimeline2D`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeformKey2D {
    pub time: f32,
    pub offset: u16,
    pub deltas: Vec<Vec2>,
    pub curve: ScalarCurveSegment2D,
}

impl DeformKey2D {
    pub fn delta_at(&self, index: usize) -> Vec2 {
        let start = usize::from(self.offset);
        if index >= start && index < start + self.deltas.len() {
            self.deltas[index - start]
        } else {
            Vec2::ZERO
        }
    }
}

/// Free-form vertex deformation timeline targeting `(slot, skin, attachment)`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeformTimeline2D {
    pub slot: u16,
    /// `None` matches default-skin and skin-independent attachments; `Some(name)`
    /// applies only when the active skin matches `name`.
    pub skin: Option<String>,
    pub attachment: String,
    pub vertex_count: u16,
    pub keys: Vec<DeformKey2D>,
}

impl DeformTimeline2D {
    pub fn first_time(&self) -> f32 {
        self.keys[0].time
    }

    pub fn last_time(&self) -> f32 {
        self.keys[self.keys.len() - 1].time
    }

    pub fn validate(&self) -> Result<f32, &'static str> {
        if self.slot as usize >= MAX_SLOTS_2D {
            return Err("deform timeline slot exceeds MAX_SLOTS_2D");
        }
        if self.attachment.is_empty() {
            return Err("deform timeline attachment name must not be empty");
        }
        if self.skin.as_ref().is_some_and(String::is_empty) {
            return Err("deform timeline skin filter must not be empty when Some");
        }
        let vcount = usize::from(self.vertex_count);
        if vcount == 0 || vcount > MAX_ATTACHMENT_VERTICES_2D {
            return Err("deform timeline vertex_count must be in 1..=MAX_ATTACHMENT_VERTICES_2D");
        }
        if self.keys.is_empty() || self.keys.len() > MAX_CURVE_KEYS {
            return Err("deform timeline key count must be in 1..=MAX_CURVE_KEYS");
        }
        for key in &self.keys {
            if !key.time.is_finite() || key.time < 0.0 {
                return Err("deform key timestamp must be finite and >= 0");
            }
            if usize::from(key.offset) + key.deltas.len() > vcount {
                return Err("deform key sparse range exceeds vertex_count");
            }
            if key.deltas.iter().any(|d| !d.is_finite()) {
                return Err("deform key vertex delta must be finite");
            }
        }
        for pair in self.keys.windows(2) {
            let (k0, k1) = (&pair[0], &pair[1]);
            if k0.time >= k1.time {
                return Err("deform key timestamps must be strictly ascending");
            }
            if let CurveSegment2D::Bezier([handles]) = k0.curve {
                validate_bezier_handles_2d(k0.time, k1.time, handles)?;
            }
        }
        if let CurveSegment2D::Bezier([handles]) = self.keys[self.keys.len() - 1].curve
            && handles.iter().any(|v| !v.is_finite())
        {
            return Err("trailing deform key Bezier handles must be finite");
        }
        Ok(self.last_time())
    }

    /// Samples the `vertex_count` FFD delta vector at `time >= first_time()` into `out`.
    pub fn sample_into(&self, time: f32, out: &mut Vec<Vec2>) -> bool {
        let vcount = usize::from(self.vertex_count);
        if self.keys.is_empty() || !time.is_finite() || time < self.first_time() {
            return false;
        }
        out.clear();
        out.resize(vcount, Vec2::ZERO);

        let len = self.keys.len();
        if len == 1 || time <= self.keys[0].time {
            let k = &self.keys[0];
            let start = usize::from(k.offset);
            out[start..(start + k.deltas.len())].copy_from_slice(&k.deltas);
            return true;
        }
        let last = &self.keys[len - 1];
        if time >= last.time {
            let start = usize::from(last.offset);
            out[start..(start + last.deltas.len())].copy_from_slice(&last.deltas);
            return true;
        }

        let (idx, alpha) = find_segment_by(
            len,
            |i| self.keys[i].time,
            |t| self.keys.binary_search_by(|k| k.time.total_cmp(&t)),
            time,
        );
        let k0 = &self.keys[idx];
        let k1 = &self.keys[idx + 1];
        let frac = match k0.curve {
            CurveSegment2D::Stepped => {
                let start = usize::from(k0.offset);
                out[start..(start + k0.deltas.len())].copy_from_slice(&k0.deltas);
                return true;
            }
            CurveSegment2D::Linear => alpha,
            CurveSegment2D::Bezier([[cx1, cy1, cx2, cy2]]) => {
                let u = CubicSegment::new([k0.time, cx1, cx2, k1.time]).parameter_at(time);
                CubicSegment::new([0.0_f64, f64::from(cy1), f64::from(cy2), 1.0_f64]).value(f64::from(u)) as f32
            }
        };

        let active_start = usize::from(k0.offset.min(k1.offset));
        let active_end = (usize::from(k0.offset) + k0.deltas.len()).max(usize::from(k1.offset) + k1.deltas.len());
        for (i, slot_out) in out.iter_mut().enumerate().take(active_end).skip(active_start) {
            let d0 = k0.delta_at(i);
            let d1 = k1.delta_at(i);
            *slot_out = d0 + (d1 - d0) * frac;
        }
        true
    }
}

/// One keyframe of an [`IKConstraintTimeline2D`]: continuous `(mix, softness)`
/// plus discrete `(bend_direction, compress, stretch)`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IKConstraintKey2D {
    pub time: f32,
    pub mix: f32,
    pub softness: f32,
    pub bend_direction: i8,
    pub compress: bool,
    pub stretch: bool,
    pub curve: CurveSegment2D<2>,
}

/// Sampled value of an [`IKConstraintTimeline2D`] at a timestamp.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SampledIK2D {
    pub mix: f32,
    pub softness: f32,
    pub bend_direction: i8,
    pub compress: bool,
    pub stretch: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IKConstraintTimeline2D {
    pub constraint: u16,
    pub keys: Vec<IKConstraintKey2D>,
}

impl IKConstraintTimeline2D {
    pub fn first_time(&self) -> f32 {
        self.keys[0].time
    }

    pub fn validate(&self) -> Result<f32, &'static str> {
        if usize::from(self.constraint) >= MAX_CONSTRAINTS_2D {
            return Err("IK timeline constraint index exceeds MAX_CONSTRAINTS_2D");
        }
        if self.keys.is_empty() || self.keys.len() > MAX_CURVE_KEYS {
            return Err("IK timeline key count must be in 1..=MAX_CURVE_KEYS");
        }
        for key in &self.keys {
            if !key.time.is_finite() || key.time < 0.0 || !key.mix.is_finite() || !key.softness.is_finite() {
                return Err("IK timeline key timestamp, mix, and softness must be finite");
            }
            if key.softness < 0.0 || (key.bend_direction != -1 && key.bend_direction != 1) {
                return Err("IK timeline key requires softness >= 0 and bend_direction in {-1, 1}");
            }
        }
        for pair in self.keys.windows(2) {
            let (k0, k1) = (&pair[0], &pair[1]);
            if k0.time >= k1.time {
                return Err("IK timeline timestamps must be strictly ascending");
            }
            if let CurveSegment2D::Bezier(handles) = &k0.curve {
                for &ch in handles {
                    validate_bezier_handles_2d(k0.time, k1.time, ch)?;
                }
            }
        }
        if let CurveSegment2D::Bezier(handles) = &self.keys[self.keys.len() - 1].curve
            && handles.iter().flatten().any(|v| !v.is_finite())
        {
            return Err("trailing IK key Bezier handles must be finite");
        }
        Ok(self.keys[self.keys.len() - 1].time)
    }

    pub fn sample_if_active(&self, time: f32) -> Option<SampledIK2D> {
        if self.keys.is_empty() || !time.is_finite() || time < self.first_time() {
            return None;
        }
        let len = self.keys.len();
        if len == 1 || time <= self.keys[0].time {
            let k = &self.keys[0];
            return Some(SampledIK2D {
                mix: k.mix,
                softness: k.softness,
                bend_direction: k.bend_direction,
                compress: k.compress,
                stretch: k.stretch,
            });
        }
        let last = &self.keys[len - 1];
        if time >= last.time {
            return Some(SampledIK2D {
                mix: last.mix,
                softness: last.softness,
                bend_direction: last.bend_direction,
                compress: last.compress,
                stretch: last.stretch,
            });
        }
        let (idx, alpha) = find_segment_by(
            len,
            |i| self.keys[i].time,
            |t| self.keys.binary_search_by(|k| k.time.total_cmp(&t)),
            time,
        );
        let k0 = &self.keys[idx];
        let k1 = &self.keys[idx + 1];
        let (mix, softness) = match &k0.curve {
            CurveSegment2D::Stepped => (k0.mix, k0.softness),
            CurveSegment2D::Linear => (
                k0.mix + (k1.mix - k0.mix) * alpha,
                k0.softness + (k1.softness - k0.softness) * alpha,
            ),
            CurveSegment2D::Bezier(handles) => (
                evaluate_bezier_2d(k0.time, k0.mix, handles[0], k1.time, k1.mix, time),
                evaluate_bezier_2d(k0.time, k0.softness, handles[1], k1.time, k1.softness, time),
            ),
        };
        Some(SampledIK2D {
            mix,
            softness,
            bend_direction: k0.bend_direction,
            compress: k0.compress,
            stretch: k0.stretch,
        })
    }
}

/// Instantaneous spring-reset timestamps for one (`Some(idx)`) or all (`None`) physics constraints.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PhysicsConstraintResetTimeline2D {
    pub constraint: Option<u16>,
    pub times: Vec<f32>,
}

impl PhysicsConstraintResetTimeline2D {
    pub fn validate(&self) -> Result<f32, &'static str> {
        if let Some(c) = self.constraint
            && usize::from(c) >= MAX_CONSTRAINTS_2D
        {
            return Err("physics reset timeline constraint exceeds MAX_CONSTRAINTS_2D");
        }
        if self.times.is_empty() || self.times.len() > MAX_CURVE_KEYS {
            return Err("physics reset timeline key count must be in 1..=MAX_CURVE_KEYS");
        }
        if self.times.iter().any(|t| !t.is_finite() || *t < 0.0) {
            return Err("physics reset timestamp must be finite and >= 0");
        }
        if self.times.windows(2).any(|pair| pair[0] >= pair[1]) {
            return Err("physics reset timestamps must be strictly ascending");
        }
        Ok(self.times[self.times.len() - 1])
    }
}

/// Union of all Spine 4.2 2D skeletal animation timelines in an [`AnimationClip2D`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Timeline2D {
    BoneRotate {
        bone: u16,
        curve: Curve2D<1>,
    },
    BoneTranslate {
        bone: u16,
        curve: Curve2D<2>,
    },
    BoneTranslateX {
        bone: u16,
        curve: Curve2D<1>,
    },
    BoneTranslateY {
        bone: u16,
        curve: Curve2D<1>,
    },
    BoneScale {
        bone: u16,
        curve: Curve2D<2>,
    },
    BoneScaleX {
        bone: u16,
        curve: Curve2D<1>,
    },
    BoneScaleY {
        bone: u16,
        curve: Curve2D<1>,
    },
    BoneShear {
        bone: u16,
        curve: Curve2D<2>,
    },
    BoneShearX {
        bone: u16,
        curve: Curve2D<1>,
    },
    BoneShearY {
        bone: u16,
        curve: Curve2D<1>,
    },
    BoneInherit {
        bone: u16,
        curve: SteppedCurve2D<BoneInheritMode>,
    },
    SlotAttachment {
        slot: u16,
        curve: SteppedCurve2D<Option<String>>,
    },
    SlotRgba {
        slot: u16,
        curve: Curve2D<4>,
    },
    SlotRgb {
        slot: u16,
        curve: Curve2D<3>,
    },
    SlotAlpha {
        slot: u16,
        curve: Curve2D<1>,
    },
    SlotRgba2 {
        slot: u16,
        curve: Curve2D<7>,
    },
    SlotRgb2 {
        slot: u16,
        curve: Curve2D<6>,
    },
    Deform(DeformTimeline2D),
    Sequence(SequenceTimeline2D),
    DrawOrder {
        curve: SteppedCurve2D<Option<Vec<u16>>>,
    },
    IKConstraint(IKConstraintTimeline2D),
    TransformConstraint {
        constraint: u16,
        curve: Curve2D<6>,
    },
    PathConstraintPosition {
        constraint: u16,
        curve: Curve2D<1>,
    },
    PathConstraintSpacing {
        constraint: u16,
        curve: Curve2D<1>,
    },
    PathConstraintMix {
        constraint: u16,
        curve: Curve2D<3>,
    },
    PhysicsConstraint {
        constraint: Option<u16>,
        channel: PhysicsChannel2D,
        curve: Curve2D<1>,
    },
    PhysicsConstraintReset(PhysicsConstraintResetTimeline2D),
}

impl Timeline2D {
    /// Emits each [`PropertyId2D`] controlled by this timeline.
    pub fn for_each_property_id(&self, physics_count: u16, mut emit: impl FnMut(PropertyId2D)) {
        use prop_kind::*;
        match self {
            Self::BoneRotate { bone, .. } => emit(PropertyId2D::new(BONE_ROTATE, *bone, 0)),
            Self::BoneTranslate { bone, .. } => {
                emit(PropertyId2D::new(BONE_TRANSLATE_X, *bone, 0));
                emit(PropertyId2D::new(BONE_TRANSLATE_Y, *bone, 0));
            }
            Self::BoneTranslateX { bone, .. } => emit(PropertyId2D::new(BONE_TRANSLATE_X, *bone, 0)),
            Self::BoneTranslateY { bone, .. } => emit(PropertyId2D::new(BONE_TRANSLATE_Y, *bone, 0)),
            Self::BoneScale { bone, .. } => {
                emit(PropertyId2D::new(BONE_SCALE_X, *bone, 0));
                emit(PropertyId2D::new(BONE_SCALE_Y, *bone, 0));
            }
            Self::BoneScaleX { bone, .. } => emit(PropertyId2D::new(BONE_SCALE_X, *bone, 0)),
            Self::BoneScaleY { bone, .. } => emit(PropertyId2D::new(BONE_SCALE_Y, *bone, 0)),
            Self::BoneShear { bone, .. } => {
                emit(PropertyId2D::new(BONE_SHEAR_X, *bone, 0));
                emit(PropertyId2D::new(BONE_SHEAR_Y, *bone, 0));
            }
            Self::BoneShearX { bone, .. } => emit(PropertyId2D::new(BONE_SHEAR_X, *bone, 0)),
            Self::BoneShearY { bone, .. } => emit(PropertyId2D::new(BONE_SHEAR_Y, *bone, 0)),
            Self::BoneInherit { bone, .. } => emit(PropertyId2D::new(BONE_INHERIT, *bone, 0)),
            Self::SlotAttachment { slot, .. } => emit(PropertyId2D::new(SLOT_ATTACHMENT, *slot, 0)),
            Self::SlotRgba { slot, .. } => {
                emit(PropertyId2D::new(SLOT_RGB, *slot, 0));
                emit(PropertyId2D::new(SLOT_ALPHA, *slot, 0));
            }
            Self::SlotRgb { slot, .. } => emit(PropertyId2D::new(SLOT_RGB, *slot, 0)),
            Self::SlotAlpha { slot, .. } => emit(PropertyId2D::new(SLOT_ALPHA, *slot, 0)),
            Self::SlotRgba2 { slot, .. } => {
                emit(PropertyId2D::new(SLOT_RGB, *slot, 0));
                emit(PropertyId2D::new(SLOT_ALPHA, *slot, 0));
                emit(PropertyId2D::new(SLOT_DARK_RGB, *slot, 0));
            }
            Self::SlotRgb2 { slot, .. } => {
                emit(PropertyId2D::new(SLOT_RGB, *slot, 0));
                emit(PropertyId2D::new(SLOT_DARK_RGB, *slot, 0));
            }
            Self::Deform(d) => emit(PropertyId2D::new(SLOT_DEFORM, d.slot, 0)),
            Self::Sequence(s) => emit(PropertyId2D::new(SLOT_SEQUENCE, s.slot, 0)),
            Self::DrawOrder { .. } => emit(PropertyId2D::new(DRAW_ORDER, 0, 0)),
            Self::IKConstraint(ik) => emit(PropertyId2D::new(IK_CONSTRAINT, ik.constraint, 0)),
            Self::TransformConstraint { constraint, .. } => {
                emit(PropertyId2D::new(TRANSFORM_CONSTRAINT, *constraint, 0));
            }
            Self::PathConstraintPosition { constraint, .. } => {
                emit(PropertyId2D::new(PATH_POSITION, *constraint, 0));
            }
            Self::PathConstraintSpacing { constraint, .. } => {
                emit(PropertyId2D::new(PATH_SPACING, *constraint, 0));
            }
            Self::PathConstraintMix { constraint, .. } => emit(PropertyId2D::new(PATH_MIX, *constraint, 0)),
            Self::PhysicsConstraint {
                constraint, channel, ..
            } => {
                let ch = *channel as u16;
                match constraint {
                    Some(idx) => emit(PropertyId2D::new(PHYSICS_CHANNEL, *idx, ch)),
                    None => {
                        for idx in 0..physics_count {
                            emit(PropertyId2D::new(PHYSICS_CHANNEL, idx, ch));
                        }
                    }
                }
            }
            Self::PhysicsConstraintReset(_) => {}
        }
    }

    pub fn validate(&self) -> Result<f32, &'static str> {
        let check_bone = |b: u16| -> Result<(), &'static str> {
            if usize::from(b) >= MAX_BONES_2D {
                Err("timeline bone index exceeds MAX_BONES_2D")
            } else {
                Ok(())
            }
        };
        let check_slot = |s: u16| -> Result<(), &'static str> {
            if usize::from(s) >= MAX_SLOTS_2D {
                Err("timeline slot index exceeds MAX_SLOTS_2D")
            } else {
                Ok(())
            }
        };
        let check_constraint = |c: u16| -> Result<(), &'static str> {
            if usize::from(c) >= MAX_CONSTRAINTS_2D {
                Err("timeline constraint index exceeds MAX_CONSTRAINTS_2D")
            } else {
                Ok(())
            }
        };

        match self {
            Self::BoneRotate { bone, curve }
            | Self::BoneTranslateX { bone, curve }
            | Self::BoneTranslateY { bone, curve }
            | Self::BoneScaleX { bone, curve }
            | Self::BoneScaleY { bone, curve }
            | Self::BoneShearX { bone, curve }
            | Self::BoneShearY { bone, curve } => {
                check_bone(*bone)?;
                curve.validate()
            }
            Self::BoneTranslate { bone, curve } | Self::BoneScale { bone, curve } | Self::BoneShear { bone, curve } => {
                check_bone(*bone)?;
                curve.validate()
            }
            Self::BoneInherit { bone, curve } => {
                check_bone(*bone)?;
                curve.validate()
            }
            Self::SlotAttachment { slot, curve } => {
                check_slot(*slot)?;
                if curve
                    .values()
                    .iter()
                    .any(|opt| opt.as_ref().is_some_and(String::is_empty))
                {
                    return Err("slot attachment timeline name must not be empty when Some");
                }
                curve.validate()
            }
            Self::SlotRgba { slot, curve } => {
                check_slot(*slot)?;
                validate_unit_color_curve(curve)?;
                curve.validate()
            }
            Self::SlotRgb { slot, curve } => {
                check_slot(*slot)?;
                validate_unit_color_curve(curve)?;
                curve.validate()
            }
            Self::SlotAlpha { slot, curve } => {
                check_slot(*slot)?;
                validate_unit_color_curve(curve)?;
                curve.validate()
            }
            Self::SlotRgba2 { slot, curve } => {
                check_slot(*slot)?;
                validate_unit_color_curve(curve)?;
                curve.validate()
            }
            Self::SlotRgb2 { slot, curve } => {
                check_slot(*slot)?;
                validate_unit_color_curve(curve)?;
                curve.validate()
            }
            Self::Deform(deform) => deform.validate(),
            Self::Sequence(seq) => {
                check_slot(seq.slot)?;
                if !seq.default_delay.is_finite() || seq.default_delay < 0.0 {
                    return Err("sequence timeline default_delay must be finite and >= 0");
                }
                if seq.curve.values().iter().any(|v| !v.delay.is_finite() || v.delay < 0.0) {
                    return Err("sequence key delay must be finite and >= 0");
                }
                seq.curve.validate()
            }
            Self::DrawOrder { curve } => {
                let last = curve.validate()?;
                for order in curve.values().iter().flatten() {
                    if order.is_empty() || order.len() > MAX_SLOTS_2D {
                        return Err("draw order permutation length must be in 1..=MAX_SLOTS_2D");
                    }
                    let count = order.len();
                    let mut seen = vec![false; count];
                    for &slot in order {
                        let idx = usize::from(slot);
                        if idx >= count || seen[idx] {
                            return Err("draw order entry is not a valid slot permutation");
                        }
                        seen[idx] = true;
                    }
                }
                Ok(last)
            }
            Self::IKConstraint(ik) => ik.validate(),
            Self::TransformConstraint { constraint, curve } => {
                check_constraint(*constraint)?;
                curve.validate()
            }
            Self::PathConstraintPosition { constraint, curve } | Self::PathConstraintSpacing { constraint, curve } => {
                check_constraint(*constraint)?;
                curve.validate()
            }
            Self::PathConstraintMix { constraint, curve } => {
                check_constraint(*constraint)?;
                curve.validate()
            }
            Self::PhysicsConstraint { constraint, curve, .. } => {
                if let Some(c) = constraint {
                    check_constraint(*c)?;
                }
                curve.validate()
            }
            Self::PhysicsConstraintReset(reset) => reset.validate(),
        }
    }
}

fn validate_unit_color_curve<const N: usize>(curve: &Curve2D<N>) -> Result<(), &'static str> {
    if curve
        .keys()
        .iter()
        .any(|k| k.values.iter().any(|&c| !c.is_finite() || !(0.0..=1.0).contains(&c)))
    {
        return Err("slot color keyframe channels must lie in 0..=1");
    }
    Ok(())
}

/// On-disk stored representation of an [`AnimationClip2D`].
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredAnimationClip2D {
    pub version: u32,
    pub name: String,
    pub skeleton: AssetId,
    pub duration: f32,
    pub timelines: Vec<Timeline2D>,
    pub tags: Vec<AnimationTag>,
    #[serde(default)]
    pub sync_markers: Vec<SyncMarker>,
}

/// Validation failure when constructing or decoding an [`AnimationClip2D`].
#[derive(Debug, Clone, PartialEq)]
pub enum AnimationClip2DValidationError {
    UnsupportedVersion(u32),
    EmptyName,
    InvalidDuration(f32),
    TooManyTimelines(usize),
    TooManyTags(usize),
    TooManySyncMarkers(usize),
    Timeline { index: usize, reason: &'static str },
    TimelineExceedsDuration { index: usize, last_key: f32, duration: f32 },
    InvalidTag { index: usize, reason: &'static str },
    InvalidSyncMarker { index: usize, reason: &'static str },
}

impl fmt::Display for AnimationClip2DValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedVersion(v) => write!(f, "unsupported clip format version {v}; expected 0"),
            Self::EmptyName => write!(f, "animation clip name must not be empty"),
            Self::InvalidDuration(d) => write!(f, "animation clip duration {d} must be finite and >= 0"),
            Self::TooManyTimelines(n) => {
                write!(f, "animation clip timeline count {n} exceeds {MAX_CLIP_TIMELINES_2D}")
            }
            Self::TooManyTags(n) => write!(f, "animation clip tag count {n} exceeds {MAX_CLIP_TAGS_2D}"),
            Self::TooManySyncMarkers(n) => {
                write!(
                    f,
                    "animation clip sync marker count {n} exceeds {MAX_CLIP_SYNC_MARKERS_2D}"
                )
            }
            Self::Timeline { index, reason } => write!(f, "timeline {index} invalid: {reason}"),
            Self::TimelineExceedsDuration {
                index,
                last_key,
                duration,
            } => write!(
                f,
                "timeline {index} ends at {last_key}s beyond clip duration {duration}s"
            ),
            Self::InvalidTag { index, reason } => write!(f, "animation tag {index} invalid: {reason}"),
            Self::InvalidSyncMarker { index, reason } => write!(f, "sync marker {index} invalid: {reason}"),
        }
    }
}

impl std::error::Error for AnimationClip2DValidationError {}

/// Immutable validated 2D skeletal animation clip asset (`acacia.animation2d.animationclip2d`).
#[derive(Debug, Clone)]
pub struct AnimationClip2D {
    name: String,
    skeleton: AssetId,
    duration: f32,
    timelines: Vec<Timeline2D>,
    tags: Vec<AnimationTag>,
    #[cfg_attr(not(feature = "render"), allow(dead_code))]
    sync_markers: Vec<SyncMarker>,
}

impl Resource for AnimationClip2D {}

impl Asset for AnimationClip2D {
    const TYPE_NAME: &'static str = "acacia.animation2d.animationclip2d";
}

impl AnimationClip2D {
    pub(crate) fn from_stored(stored: StoredAnimationClip2D) -> Result<Self, AnimationClip2DValidationError> {
        if stored.version != ANIMATION_CLIP_2D_FORMAT_VERSION {
            return Err(AnimationClip2DValidationError::UnsupportedVersion(stored.version));
        }
        if stored.name.is_empty() {
            return Err(AnimationClip2DValidationError::EmptyName);
        }
        if !stored.duration.is_finite() || stored.duration < 0.0 {
            return Err(AnimationClip2DValidationError::InvalidDuration(stored.duration));
        }
        if stored.timelines.len() > MAX_CLIP_TIMELINES_2D {
            return Err(AnimationClip2DValidationError::TooManyTimelines(stored.timelines.len()));
        }
        if stored.tags.len() > MAX_CLIP_TAGS_2D {
            return Err(AnimationClip2DValidationError::TooManyTags(stored.tags.len()));
        }
        if stored.sync_markers.len() > MAX_CLIP_SYNC_MARKERS_2D {
            return Err(AnimationClip2DValidationError::TooManySyncMarkers(
                stored.sync_markers.len(),
            ));
        }

        for (index, timeline) in stored.timelines.iter().enumerate() {
            let last_key = timeline
                .validate()
                .map_err(|reason| AnimationClip2DValidationError::Timeline { index, reason })?;
            if last_key > stored.duration + 1e-6 {
                return Err(AnimationClip2DValidationError::TimelineExceedsDuration {
                    index,
                    last_key,
                    duration: stored.duration,
                });
            }
        }

        for (index, tag) in stored.tags.iter().enumerate() {
            if tag.name.is_empty() {
                return Err(AnimationClip2DValidationError::InvalidTag {
                    index,
                    reason: "tag name must not be empty",
                });
            }
            let start = animation_tag_start_time(tag);
            let end = animation_tag_end_time(tag);
            if !start.is_finite() || !end.is_finite() || start < 0.0 || end < start || end > stored.duration + 1e-6 {
                return Err(AnimationClip2DValidationError::InvalidTag {
                    index,
                    reason: "tag [start_time, end_time] must be finite within 0..=duration",
                });
            }
        }

        let mut sync_markers = stored.sync_markers;
        for (index, marker) in sync_markers.iter().enumerate() {
            if marker.name.trim().is_empty() {
                return Err(AnimationClip2DValidationError::InvalidSyncMarker {
                    index,
                    reason: "sync marker name must not be empty",
                });
            }
            if !marker.time.is_finite() || marker.time < 0.0 || marker.time > stored.duration + 1e-6 {
                return Err(AnimationClip2DValidationError::InvalidSyncMarker {
                    index,
                    reason: "sync marker time must be finite within 0..=duration",
                });
            }
        }
        sync_markers.sort_by(|a, b| a.time.total_cmp(&b.time));

        Ok(Self {
            name: stored.name,
            skeleton: stored.skeleton,
            duration: stored.duration,
            timelines: stored.timelines,
            tags: stored.tags,
            sync_markers,
        })
    }

    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    pub(crate) fn skeleton_id(&self) -> AssetId {
        self.skeleton
    }

    pub fn duration(&self) -> f32 {
        self.duration
    }

    pub(crate) fn timelines(&self) -> &[Timeline2D] {
        &self.timelines
    }

    pub(crate) fn tags(&self) -> &[AnimationTag] {
        &self.tags
    }

    #[cfg(feature = "render")]
    pub(crate) fn sync_markers(&self) -> &[SyncMarker] {
        &self.sync_markers
    }
}

/// Helper used by discrete reset crossing checks via [`step_index_by`].
pub(crate) fn any_timestamp_in_closed_open_or_start(times: &[f32], low: f32, high: f32, include_zero: bool) -> bool {
    if times.is_empty() {
        return false;
    }
    if include_zero && times[0] == 0.0 && high > 0.0 {
        return true;
    }
    let idx = step_index_by(times, high);
    let t = times[idx];
    t > low && t <= high
}
