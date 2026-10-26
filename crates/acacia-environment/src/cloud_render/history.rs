use std::sync::{
    atomic::{AtomicU8, Ordering},
    Arc, Mutex, PoisonError,
};

use acacia_gpu::{api::Texture, GpuDeviceId, GpuError, TextureHandle};
use acacia_render::CurrentViewHistory;
use acacia_render3d::CloudQuality;
use glam::{Mat4, Vec2, Vec3};

use super::params::GpuClouds;
use crate::environment_capture::SkyKey;

pub(super) const FIELDS: [&str; 4] = [
    "cloud_history_surface",
    "cloud_history_background",
    "cloud_history_depth",
    "cloud_history_metadata",
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum CloudSkyKey {
    Captured(SkyKey),
    External(u64),
    Empty,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct CloudCompatibility {
    pub physical: GpuClouds,
    pub weather: TextureHandle,
    pub sky: CloudSkyKey,
    pub wind: Vec2,
    pub quality: CloudQuality,
}

impl CloudCompatibility {
    /// `physical` comes from the canonical scene parameter owner at unit exposure.
    pub fn new(
        mut physical: GpuClouds,
        weather: TextureHandle,
        sky: CloudSkyKey,
        wind: Vec2,
        quality: CloudQuality,
    ) -> Self {
        physical.offset = [0.0, 0.0, 0.0, 1.0];
        Self {
            physical,
            weather,
            sky,
            wind,
            quality,
        }
    }
}

/// Exact bits of the actual published fields used by cloud rays. Private
/// cloud jitter, frame bookkeeping and pre-exposure do not change these rays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct CloudRayKey {
    matrices: [[[u32; 4]; 4]; 4],
    position_near: [u32; 4],
    far: u32,
}

impl CloudRayKey {
    pub fn new(camera: &acacia_material::CameraUniforms) -> Option<Self> {
        let matrices = [
            camera.view,
            camera.proj,
            camera.view_proj,
            camera.inv_view_proj,
        ];
        let position_near = [
            camera.camera_position[0],
            camera.camera_position[1],
            camera.camera_position[2],
            camera.near,
        ];
        if !matrices
            .iter()
            .flatten()
            .flatten()
            .copied()
            .all(f32::is_finite)
            || !position_near.into_iter().all(f32::is_finite)
            || !camera.far.is_finite()
            || !matrices.iter().all(|matrix| {
                let determinant = Mat4::from_cols_array_2d(matrix).determinant();
                determinant.is_finite() && determinant != 0.0
            })
        {
            return None;
        }
        Some(Self {
            matrices: matrices.map(|matrix| matrix.map(|column| column.map(f32::to_bits))),
            position_near: position_near.map(f32::to_bits),
            far: camera.far.to_bits(),
        })
    }

    fn inverse(&self) -> Mat4 {
        Mat4::from_cols_array_2d(&self.matrices[3].map(|column| column.map(f32::from_bits)))
    }

    /// Certify a constant longitudinal ray plane over the entire UV domain.
    /// The shader still verifies the actual canonical direction is that axis.
    fn parallel_axis(&self, previous: &Self, wind: Vec2) -> Option<u32> {
        let projection = self.matrices[1].map(|column| column.map(f32::from_bits));
        if self.matrices[1] != previous.matrices[1]
            || self.position_near[3] != previous.position_near[3]
            || self.far != previous.far
            || projection[3][3].abs() <= 0.5
            || (0..3).any(|column| projection[column][3] != 0.0)
            || (0..3)
                .any(|column| self.matrices[0][column][..3] != previous.matrices[0][column][..3])
        {
            return None;
        }
        let inverse = self.inverse().to_cols_array_2d();
        let old_inverse = previous.inverse().to_cols_array_2d();
        if (0..3).any(|column| inverse[column][3] != 0.0 || old_inverse[column][3] != 0.0)
            || inverse[3][3] == 0.0
            || inverse[3][3].to_bits() != old_inverse[3][3].to_bits()
        {
            return None;
        }
        let wind = [wind.x, 0.0, wind.y];
        (0..3)
            .find(|&axis| {
                wind[axis] == 0.0
                    && (0..2).all(|column| {
                        inverse[column][axis] == 0.0 && old_inverse[column][axis] == 0.0
                    })
                    && inverse[3][axis].to_bits() == old_inverse[3][axis].to_bits()
            })
            .map(|axis| axis as u32)
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct CloudFrame {
    pub compatibility: CloudCompatibility,
    pub target: acacia_material::PipelineTarget,
    pub frame_index: u64,
    pub phase: u64,
    pub size: (u32, u32),
    pub view_projection: Mat4,
    pub rays: Option<CloudRayKey>,
    pub time: f64,
    pub delta: f32,
    pub pre_exposure: f32,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct CloudReprojection {
    pub previous_view_projection: Mat4,
    pub previous_inverse: Mat4,
    pub wind_delta: Vec3,
    pub exposure_ratio: f32,
    pub stationary_background: bool,
    pub parallel_axis: Option<u32>,
}

impl CloudFrame {
    pub fn remaining_frames(&self, phases: u32, previous_time: Option<f64>) -> u32 {
        let remaining = u64::from(phases)
            .saturating_mul(2)
            .saturating_sub(self.phase)
            .min(u64::from(u32::MAX)) as u32;
        let advancing = self.compatibility.wind != Vec2::ZERO
            && previous_time.is_some_and(|previous| self.time > previous);
        remaining.max(u32::from(advancing))
    }

    pub fn reproject_from(&self, previous: &Self) -> Option<CloudReprojection> {
        if previous.compatibility != self.compatibility
            || previous.target != self.target
            || previous.frame_index.checked_add(1) != Some(self.frame_index)
            || previous.size != self.size
            || self.size.0 == 0
            || self.size.1 == 0
            || !self.view_projection.is_finite()
            || !previous.view_projection.is_finite()
            || !self.time.is_finite()
            || !previous.time.is_finite()
            || !self.delta.is_finite()
            || self.delta < 0.0
        {
            return None;
        }
        let elapsed = self.time - previous.time;
        // A render-only frame can leave time unchanged. Advancing time must
        // match the frame's delta; seeks cannot silently advect old clouds.
        let tolerance = 1.0e-6 + f64::EPSILON * self.time.abs().max(previous.time.abs()) * 4.0;
        if elapsed < 0.0 || (elapsed != 0.0 && (elapsed - f64::from(self.delta)).abs() > tolerance)
        {
            return None;
        }
        if !self.pre_exposure.is_finite()
            || self.pre_exposure <= 0.0
            || !previous.pre_exposure.is_finite()
            || previous.pre_exposure <= 0.0
        {
            return None;
        }
        let exposure_ratio = self.pre_exposure / previous.pre_exposure;
        let wind = self.compatibility.wind;
        let wind_delta = Vec3::new(wind.x * elapsed as f32, 0.0, wind.y * elapsed as f32);
        let previous_inverse = previous
            .rays
            .map_or_else(|| previous.view_projection.inverse(), |rays| rays.inverse());
        let parallel_axis = self
            .rays
            .zip(previous.rays)
            .and_then(|(rays, previous)| rays.parallel_axis(&previous, self.compatibility.wind));
        if !exposure_ratio.is_finite()
            || exposure_ratio <= 0.0
            || !wind_delta.is_finite()
            || !previous_inverse.is_finite()
            || !self.view_projection.inverse().is_finite()
        {
            return None;
        }
        Some(CloudReprojection {
            previous_view_projection: previous.view_projection,
            previous_inverse,
            parallel_axis,
            wind_delta,
            exposure_ratio,
            stationary_background: (elapsed == 0.0 || wind == Vec2::ZERO)
                && wind_delta == Vec3::ZERO
                && self.rays.is_some()
                && self.rays == previous.rays,
        })
    }
}

#[derive(Clone, Copy)]
pub(super) enum CloudStage {
    March,
    Resolve,
    Composite,
}

/// One output's encoding attempt. Errors are terminal; a later callback
/// or pooled texture identity cannot turn that attempt into a success.
#[derive(Default)]
pub(super) struct CloudAttempt(AtomicU8);

impl CloudAttempt {
    pub fn finish<T>(&self, stage: CloudStage, result: &Result<T, GpuError>) {
        let state = self.0.load(Ordering::Acquire);
        let (valid, bit) = match stage {
            CloudStage::March => (state == 0, 1),
            CloudStage::Resolve => (state == 1, 2),
            CloudStage::Composite => (state == 1 || state == 3, 4),
        };
        if result.is_err() || !valid {
            self.0.store(8, Ordering::Release);
        } else {
            self.0.fetch_or(bit, Ordering::AcqRel);
        }
    }

    pub fn ready(&self, needs_resolve: bool) -> bool {
        self.0.load(Ordering::Acquire) == if needs_resolve { 3 } else { 1 }
    }

    fn complete(&self) -> bool {
        self.0.load(Ordering::Acquire) == 7
    }
}

struct RecordedCloudFrame {
    frame: CloudFrame,
    fields: [TextureHandle; 4],
    attempt: Arc<CloudAttempt>,
}

#[derive(Default)]
struct CloudHistoryState {
    device: Option<GpuDeviceId>,
    noise: Option<Arc<[Texture; 2]>>,
    active: Option<Arc<CloudAttempt>>,
    recorded: Option<RecordedCloudFrame>,
}

impl CloudHistoryState {
    fn begin(&mut self, attempt: &Arc<CloudAttempt>) {
        self.active = Some(Arc::clone(attempt));
        self.recorded = None;
        self.noise = None;
    }

    fn record(
        &mut self,
        frame: CloudFrame,
        fields: [TextureHandle; 4],
        attempt: &Arc<CloudAttempt>,
    ) -> bool {
        if self
            .active
            .as_ref()
            .is_some_and(|active| Arc::ptr_eq(active, attempt))
            && attempt.ready(true)
        {
            self.recorded = Some(RecordedCloudFrame {
                frame,
                fields,
                attempt: Arc::clone(attempt),
            });
            true
        } else {
            false
        }
    }

    fn previous(
        &self,
        history: &CurrentViewHistory,
        current: &CloudFrame,
    ) -> Option<PreviousCloudFrame> {
        let recorded = self.recorded.as_ref()?;
        if !recorded.attempt.complete()
            || !history.is_valid()
            || retained_fields(history)? != recorded.fields
        {
            return None;
        }
        Some(PreviousCloudFrame {
            frame: recorded.frame,
            fields: recorded.fields,
            reprojection: current.reproject_from(&recorded.frame)?,
        })
    }
}

#[derive(Default)]
pub(super) struct CloudHistory(Mutex<CloudHistoryState>);

pub(super) struct PreviousCloudFrame {
    pub frame: CloudFrame,
    pub fields: [TextureHandle; 4],
    pub reprojection: CloudReprojection,
}

impl CloudHistory {
    pub fn previous(
        &self,
        device: GpuDeviceId,
        history: &CurrentViewHistory,
        current: &CloudFrame,
        noise: &Arc<[Texture; 2]>,
    ) -> Option<PreviousCloudFrame> {
        let state = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if state.device != Some(device)
            || !state
                .noise
                .as_ref()
                .is_some_and(|previous| Arc::ptr_eq(previous, noise))
        {
            return None;
        }
        state.previous(history, current)
    }

    pub fn begin_attempt(&self, device: GpuDeviceId, attempt: &Arc<CloudAttempt>) {
        let mut state = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        state.device = Some(device);
        state.begin(attempt);
    }

    /// Candidate transport is not admissible until its composite also
    /// encoded successfully and the graph actually retained all fields.
    pub fn record(
        &self,
        device: GpuDeviceId,
        frame: CloudFrame,
        fields: [TextureHandle; 4],
        attempt: &Arc<CloudAttempt>,
        noise: &Arc<[Texture; 2]>,
    ) {
        let mut state = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if state.device == Some(device) && state.record(frame, fields, attempt) {
            state.noise = Some(Arc::clone(noise));
        }
    }
}

pub(super) fn retained_fields(history: &CurrentViewHistory) -> Option<[TextureHandle; 4]> {
    Some([
        history.texture(FIELDS[0])?,
        history.texture(FIELDS[1])?,
        history.texture(FIELDS[2])?,
        history.texture(FIELDS[3])?,
    ])
}

#[cfg(test)]
#[path = "../tests/cloud_history/mod.rs"]
mod tests;
