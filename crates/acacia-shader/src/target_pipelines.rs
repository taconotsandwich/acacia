//! Pipelines a renderer builds on first use, by the target they draw into.

use std::collections::HashMap;
use std::hash::Hash;

use acacia_gpu::GpuError;

use crate::ShaderError;

/// Pipelines built the first time a target asks for them.
///
/// While a frame renders, the device compiles a new pipeline in the
/// background and its creation returns [`GpuError::PipelineNotReady`]. Such a
/// target has no pipeline yet, and its next demand asks again. Any other
/// error is final: it is reported once, and the target has no pipeline from
/// then on.
pub struct TargetPipelines<K, P> {
    /// `None` is a target whose build failed.
    built: HashMap<K, Option<P>>,
}

impl<K, P> Default for TargetPipelines<K, P> {
    fn default() -> Self {
        Self { built: HashMap::new() }
    }
}

impl<K: Eq + Hash, P: Clone> TargetPipelines<K, P> {
    /// The pipelines of `target`, built with `build` unless they are ready or
    /// have failed. `on_error` gets the error that fails the target.
    pub fn get_or_build<E: Into<ShaderError>>(
        &mut self,
        target: K,
        build: impl FnOnce() -> Result<P, E>,
        on_error: impl FnOnce(&ShaderError),
    ) -> Option<P> {
        if let Some(built) = self.built.get(&target) {
            return built.clone();
        }
        let built = match build().map_err(Into::into) {
            Ok(pipelines) => Some(pipelines),
            Err(error) if error.is_pipeline_not_ready() => return None,
            Err(error) => {
                on_error(&error);
                None
            }
        };
        self.built.insert(target, built.clone());
        built
    }

    /// The pipelines of `target`, if they are ready.
    pub fn get(&self, target: &K) -> Option<&P> {
        self.built.get(target)?.as_ref()
    }
}

/// Creates several pipelines that are only of use together.
///
/// Every creation is asked for even when an earlier one is pending, so the
/// device compiles them side by side instead of one a frame.
#[derive(Default)]
pub struct PipelineBatch {
    pending: bool,
    error: Option<ShaderError>,
}

impl PipelineBatch {
    /// Keeps `result`'s error for [`Self::finish`] and returns its value.
    pub fn take<T, E: Into<ShaderError>>(&mut self, result: Result<T, E>) -> Option<T> {
        match result.map_err(Into::into) {
            Ok(value) => Some(value),
            Err(error) if error.is_pipeline_not_ready() => {
                self.pending = true;
                None
            }
            Err(error) => {
                self.error.get_or_insert(error);
                None
            }
        }
    }

    /// `Ok` when every creation succeeded, else the first error that is not
    /// [`GpuError::PipelineNotReady`], else that one.
    pub fn finish(self) -> Result<(), ShaderError> {
        match self.error {
            Some(error) => Err(error),
            None if self.pending => Err(GpuError::PipelineNotReady.into()),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
#[path = "tests/target_pipelines/mod.rs"]
mod tests;
