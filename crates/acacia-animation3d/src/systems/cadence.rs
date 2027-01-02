use acacia_core::Entity;
use acacia_core::engine::EntityBits;

use crate::components::Animator3D;
use crate::graph::node::AnimationGraph3D;
use crate::skeleton::Skeleton3D;
use acacia_animation_core::RootMotionMode;

use super::evaluation_cache::AnimationEntityEvaluationScratch;

// ---------------------------------------------------------------------------
// Evaluation cadence
// ---------------------------------------------------------------------------

/// How often frame-clock animators evaluate their graph at each LOD level.
/// Between evaluations an animator draws its pose interpolated from the pose
/// drawn before its latest evaluation toward the evaluated one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnimationEvaluationCadence {
    /// Update frames per evaluation at each LOD level; the last entry covers
    /// higher levels. An empty table or a 0 entry evaluates every frame.
    pub frame_intervals: Vec<u8>,
}

impl Default for AnimationEvaluationCadence {
    fn default() -> Self {
        Self {
            frame_intervals: vec![1, 2, 4],
        }
    }
}

impl acacia_core::Resource for AnimationEvaluationCadence {}

impl AnimationEvaluationCadence {
    /// The evaluation interval in update frames of LOD `level`.
    pub fn interval(&self, level: u8) -> u8 {
        self.frame_intervals
            .get(usize::from(level))
            .or(self.frame_intervals.last())
            .map_or(1, |&interval| interval.max(1))
    }

    /// The interval of an animator whose simulation stays inside its pose: a
    /// frame-clock animator without ragdoll or root motion. `None` for the
    /// others, which evaluate every tick.
    pub(super) fn animator_interval(&self, fixed: bool, animator: &Animator3D, ragdoll: bool) -> Option<u8> {
        (!fixed && !ragdoll && animator.root_motion_mode == RootMotionMode::None)
            .then(|| self.interval(animator.lod_level))
    }
}

/// Frame-clock cadence bookkeeping of one animator. Rollback snapshots do not
/// capture it: a restore evaluates at once and starts it over.
#[derive(Debug, Clone, Copy)]
pub(super) struct AnimationCadence {
    /// Update frames since the latest evaluation.
    pub(super) frames_since: u16,
    /// The `dt` of the frames skipped since the latest evaluation.
    pub(super) skipped_dt: f32,
    /// The interval the latest evaluation ran at.
    pub(super) interval: u8,
}

impl Default for AnimationCadence {
    fn default() -> Self {
        Self {
            frames_since: 0,
            skipped_dt: 0.0,
            interval: 1,
        }
    }
}

impl AnimationCadence {
    /// The update frames the next evaluation covers.
    pub(super) fn frames_elapsed(&self) -> u16 {
        self.frames_since.saturating_add(1)
    }

    /// The `dt` the next evaluation covers: every skipped frame's and `dt`.
    pub(super) fn evaluation_dt(&self, dt: f32) -> f32 {
        if self.frames_since == 0 {
            dt
        } else {
            self.skipped_dt + dt
        }
    }

    pub(super) fn count_frame(&mut self) {
        self.frames_since = self.frames_since.saturating_add(1);
    }
}

/// Whether an animator at `interval` evaluates on update frame `frame`. The
/// entity index offsets the phase, so a crowd spreads its evaluations evenly
/// and a level change keeps the schedule.
pub(super) fn cadence_due(frame: u64, entity: Entity, interval: u8) -> bool {
    frame.wrapping_add(u64::from(entity.index())) % u64::from(interval) == 0
}

impl AnimationEntityEvaluationScratch {
    /// How far the drawn pose is from the pose drawn before the latest
    /// evaluation toward the evaluated one, while that evaluation was cadenced.
    pub(super) fn cadence_alpha(&self) -> Option<f32> {
        (self.cadence.interval > 1 && self.pose_history.initialized).then(|| {
            let frames = f32::from(self.cadence.frames_since) + 1.0;
            (frames / f32::from(self.cadence.interval)).min(1.0)
        })
    }

    /// Whether the drawn pose has yet to reach the latest evaluated pose.
    pub(super) fn cadence_drawing_behind(&self) -> bool {
        self.cadence_alpha().is_some_and(|alpha| alpha < 1.0)
    }

    /// Changes a cadenced animator evaluates at once, whatever its phase.
    pub(super) fn cadence_structural_change(
        &self,
        skeleton: &Skeleton3D,
        graph: &AnimationGraph3D,
        animator: &Animator3D,
    ) -> bool {
        !self.has_evaluated
            || !self.pose_history.initialized
            || std::ptr::from_ref(graph).addr() != self.graph_identity
            || std::ptr::from_ref(skeleton).addr() != self.skeleton_identity
            || animator.restore_revision != self.restore_revision
    }
}
