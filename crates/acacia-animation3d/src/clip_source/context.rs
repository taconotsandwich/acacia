use std::cell::RefCell;

use super::*;

#[derive(Debug, Clone)]
pub struct ClipSampleDiagnostic {
    pub clip: ClipSource,
    pub error: ClipSampleError,
}

/// Scratch and diagnostics for one evaluation. Never shared between characters.
pub struct ClipSamplingContext {
    target_skeleton: AssetId,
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
        Self {
            target_skeleton,
            scratch: RefCell::new(scratch),
            diagnostics: RefCell::new(Vec::new()),
        }
    }

    pub fn sample(
        &self,
        source: ClipSource,
        server: Option<&AssetServer>,
        skeleton: &Skeleton,
        previous: f32,
        cursor: f32,
        output: &mut PoseBuffer,
    ) -> Option<RootMotionDelta> {
        let result = (|| {
            let server = server.ok_or(ClipSampleError::Unavailable {
                asset: source.clip_id,
            })?;
            let loaded = source.resolve(server, self.target_skeleton)?;
            let delta = loaded.root_motion_delta(previous, cursor)?;
            loaded.sample(skeleton, cursor, output, &mut self.scratch.borrow_mut())?;
            Ok(delta)
        })();
        match result {
            Ok(delta) => Some(delta),
            Err(error) => {
                output.transforms.clone_from(&skeleton.rest_pose);
                self.diagnostics.borrow_mut().push(ClipSampleDiagnostic {
                    clip: source,
                    error,
                });
                None
            }
        }
    }

    pub fn take_diagnostics(&self) -> Vec<ClipSampleDiagnostic> {
        std::mem::take(&mut *self.diagnostics.borrow_mut())
    }

    pub fn into_scratch(self) -> ClipSamplingScratch {
        let mut scratch = self.scratch.into_inner();
        scratch.streams.finish_frame();
        scratch
    }
}
