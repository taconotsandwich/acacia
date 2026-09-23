use std::cell::RefCell;

use super::*;

#[derive(Debug, Clone)]
pub struct ClipSampleDiagnostic {
    /// The clip being sampled; `None` for a failure of another runtime asset.
    pub clip: Option<ClipSource>,
    pub error: ClipSampleError,
}

impl std::fmt::Display for ClipSampleDiagnostic {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.clip {
            Some(clip) => write!(
                formatter,
                "clip {} (retarget {:?}): {}",
                clip.clip_id, clip.retarget_map, self.error
            ),
            None => write!(formatter, "{}", self.error),
        }
    }
}

/// Scratch and diagnostics for one evaluation. Never shared between characters.
pub struct ClipSamplingContext {
    target_skeleton: AssetId,
    lod: Option<Arc<crate::skeleton::SkeletonLod>>,
    scratch: RefCell<ClipSamplingScratch>,
    diagnostics: RefCell<Vec<ClipSampleDiagnostic>>,
}

impl Default for ClipSamplingContext {
    fn default() -> Self {
        Self::new(AssetId::NIL, ClipSamplingScratch::default())
    }
}

impl ClipSamplingContext {
    pub fn new(target_skeleton: AssetId, mut scratch: ClipSamplingScratch) -> Self {
        scratch.streams.begin_frame();
        scratch.held.begin_frame();
        Self {
            target_skeleton,
            lod: None,
            scratch: RefCell::new(scratch),
            diagnostics: RefCell::new(Vec::new()),
        }
    }

    pub(crate) fn with_lod(mut self, lod: Option<Arc<crate::skeleton::SkeletonLod>>) -> Self {
        self.lod = lod;
        self
    }

    pub(crate) fn lod(&self) -> Option<&crate::skeleton::SkeletonLod> {
        self.lod.as_deref()
    }

    /// Root motion and the sampled range need only the resident clip header, so
    /// while `sampler`'s pose segment is still loading this returns the delta
    /// and holds the last pose that sampler produced (rest pose if none).
    #[allow(clippy::too_many_arguments)]
    pub fn sample(
        &self,
        sampler: ClipSampler<'_>,
        source: ClipSource,
        server: Option<&AssetServer>,
        skeleton: &Skeleton,
        previous: f32,
        cursor: f32,
        output: &mut PoseBuffer,
    ) -> Option<RootMotionDelta> {
        let (delta, error) =
            match self.sample_pose(source, server, skeleton, previous, cursor, output) {
                Ok(delta) => {
                    self.scratch
                        .borrow_mut()
                        .held
                        .store(sampler, skeleton, output);
                    return Some(delta);
                }
                Err(failure) => failure,
            };
        let held = delta.is_some()
            && self
                .scratch
                .borrow_mut()
                .held
                .restore(sampler, skeleton, output);
        if !held {
            output.transforms.clone_from(&skeleton.rest_pose);
        }
        self.diagnostics.borrow_mut().push(ClipSampleDiagnostic {
            clip: Some(source),
            error,
        });
        delta
    }

    /// A failure carries the root motion delta when only the pose segment is
    /// pending.
    fn sample_pose(
        &self,
        source: ClipSource,
        server: Option<&AssetServer>,
        skeleton: &Skeleton,
        previous: f32,
        cursor: f32,
        output: &mut PoseBuffer,
    ) -> Result<RootMotionDelta, (Option<RootMotionDelta>, ClipSampleError)> {
        let server = server.ok_or((
            None,
            ClipSampleError::Unavailable {
                asset: source.clip_id,
            },
        ))?;
        let loaded = source
            .resolve(server, self.target_skeleton)
            .map_err(|error| (None, error))?;
        let delta = loaded
            .root_motion_delta(previous, cursor)
            .map_err(|error| (None, error))?;
        let scratch = &mut self.scratch.borrow_mut();
        let sampled = match &self.lod {
            Some(lod) => loaded.sample_lod(lod, cursor, output, scratch),
            None => loaded.sample(skeleton, cursor, output, scratch),
        };
        match sampled {
            Ok(()) => Ok(delta),
            // With the header resolved, only a segment still loading is unavailable.
            Err(ClipSampleError::Unavailable { asset }) => Err((
                Some(delta),
                ClipSampleError::SegmentPending {
                    clip: source.clip_id,
                    segment: asset,
                },
            )),
            Err(error) => Err((None, error)),
        }
    }

    /// Record a runtime asset failure that is not tied to sampling one clip.
    pub(crate) fn report(&self, error: ClipSampleError) {
        self.diagnostics
            .borrow_mut()
            .push(ClipSampleDiagnostic { clip: None, error });
    }

    pub fn take_diagnostics(&self) -> Vec<ClipSampleDiagnostic> {
        std::mem::take(&mut *self.diagnostics.borrow_mut())
    }

    pub fn into_scratch(self) -> ClipSamplingScratch {
        let mut scratch = self.scratch.into_inner();
        scratch.streams.finish_frame();
        scratch.held.finish_frame();
        scratch
    }
}
