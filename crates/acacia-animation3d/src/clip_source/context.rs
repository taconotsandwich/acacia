use std::cell::RefCell;

use super::*;

#[derive(Debug, Clone)]
pub struct ClipSampleDiagnostic {
    /// The clip being sampled; `None` for a failure of another runtime asset.
    pub clip: Option<AnimationClipSource>,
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
    /// The evaluation's full target skeleton. Its identity keys the binding
    /// and motion database caches of the scratch.
    skeleton: Option<Arc<Skeleton3D>>,
    lod: Option<Arc<SkeletonLod>>,
    /// Prefetch distance per unit of cursor travel; 0 records no travel.
    travel_scale: f32,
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
            skeleton: None,
            lod: None,
            travel_scale: 0.0,
            scratch: RefCell::new(scratch),
            diagnostics: RefCell::new(Vec::new()),
        }
    }

    /// `skeleton` is the full skeleton the evaluation targets; a bone LOD set
    /// with [`Self::with_lod`] must be compiled from it.
    pub(crate) fn with_skeleton(mut self, skeleton: Arc<Skeleton3D>) -> Self {
        self.skeleton = Some(skeleton);
        self
    }

    pub(crate) fn with_lod(mut self, lod: Option<Arc<SkeletonLod>>) -> Self {
        self.lod = lod;
        self
    }

    pub(crate) fn lod(&self) -> Option<&SkeletonLod> {
        self.lod.as_deref()
    }

    /// Restarting a graph cursor must not display the previous playback's pose
    /// while its new starting segment is pending. Other samplers keep theirs.
    pub(crate) fn reset_cursor(&self, offset: u32) {
        self.scratch.borrow_mut().held.reset_cursor(offset);
    }

    /// Record the segments each sample's cursor reaches within `scale` times
    /// the distance it just moved, for [`Self::prefetch`] to admit.
    pub(crate) fn with_travel(mut self, scale: f32) -> Self {
        self.travel_scale = scale;
        self
    }

    /// Hand this evaluation's recorded travel to `prefetch`.
    pub(crate) fn prefetch(&self, prefetch: &mut ClipPrefetch, server: &AssetServer) {
        prefetch.travel(&mut self.scratch.borrow_mut().streams, server);
    }

    /// Whether `database` was baked for `full_skeleton`, the evaluation's full
    /// skeleton. Hashes each database and skeleton identity once per scratch.
    pub(crate) fn motion_database_matches(&self, database: &Arc<MotionDatabase>, full_skeleton: &Skeleton3D) -> bool {
        let Some(skeleton) = &self.skeleton else {
            return database.schema.matches(full_skeleton);
        };
        *self.scratch.borrow_mut().motion_schemas.get_or_insert_with(
            |(cached_database, cached_skeleton)| {
                Arc::ptr_eq(cached_database, database) && Arc::ptr_eq(cached_skeleton, skeleton)
            },
            || {
                let matches = database.schema.matches(skeleton);
                ((database.clone(), skeleton.clone()), matches)
            },
        )
    }

    /// Root motion and the sampled range need only the resident clip header, so
    /// while `sampler`'s pose segment is still loading this returns the delta
    /// and holds the last pose that sampler produced (rest pose if none).
    #[allow(clippy::too_many_arguments)]
    pub fn sample(
        &self,
        sampler: ClipSampler,
        source: AnimationClipSource,
        server: Option<&AssetServer>,
        skeleton: &Skeleton3D,
        previous: f32,
        cursor: f32,
        output: &mut PoseBuffer,
    ) -> Option<RootMotionDelta> {
        {
            let scratch = &mut *self.scratch.borrow_mut();
            scratch.held.exchange_segments(sampler, &mut scratch.segments);
        }
        let sampled = self.sample_pose(source, server, skeleton, previous, cursor, output);
        let scratch = &mut *self.scratch.borrow_mut();
        let (delta, error) = match sampled {
            Ok(delta) => {
                scratch.held.store(sampler, skeleton, output, &mut scratch.segments);
                return Some(delta);
            }
            Err(failure) => failure,
        };
        scratch.held.exchange_segments(sampler, &mut scratch.segments);
        let held = delta.is_some() && scratch.held.restore(sampler, skeleton, output);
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
        source: AnimationClipSource,
        server: Option<&AssetServer>,
        skeleton: &Skeleton3D,
        previous: f32,
        cursor: f32,
        output: &mut PoseBuffer,
    ) -> Result<RootMotionDelta, (Option<RootMotionDelta>, ClipSampleError)> {
        let server = server.ok_or((None, ClipSampleError::Unavailable { asset: source.clip_id }))?;
        let loaded = source
            .resolve(server, self.target_skeleton)
            .map_err(|error| (None, error))?;
        let delta = loaded
            .root_motion_delta(previous, cursor)
            .map_err(|error| (None, error))?;
        let scratch = &mut self.scratch.borrow_mut();
        let distance = (cursor - previous).abs() * self.travel_scale;
        if distance > 0.0 && distance.is_finite() {
            let travel = &mut scratch.streams.travel;
            loaded.clip.travel_segments(cursor, cursor > previous, distance, travel);
        }
        let sampled = match (&self.lod, &self.skeleton) {
            (Some(lod), _) => loaded.sample_lod(lod, cursor, output, scratch),
            (None, Some(target)) if std::ptr::eq(target.as_ref(), skeleton) => {
                loaded.sample(target, cursor, output, scratch)
            }
            // Without the evaluation's skeleton, each sample binds a new identity.
            (None, _) => loaded.sample(&Arc::new(skeleton.clone()), cursor, output, scratch),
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
