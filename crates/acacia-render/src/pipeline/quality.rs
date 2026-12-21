use acacia_loader::RendererManifest;

use crate::config::RenderConfigError;

use super::CameraRenderers;

impl CameraRenderers {
    /// The quality level set for the renderers, which they draw at from the
    /// start of the frame after it was set, or `None` while automatic
    /// selection picks the highest level the device's capabilities meet.
    /// With no level met, automatic selection draws with the render pipeline
    /// settings' own renderers and render target.
    pub fn quality_level(&self) -> Option<usize> {
        self.quality.chosen
    }

    /// Draw at quality `level`, an index into the project's quality levels,
    /// or at the one automatic selection picks for `None`, from the start of
    /// the next frame. A choice whose level the renderers already draw at
    /// assembles nothing.
    pub fn set_quality_level(&mut self, level: Option<usize>) -> Result<(), RenderConfigError> {
        let count = self
            .quality
            .manifest
            .as_ref()
            .map_or(0, |manifest| manifest.quality_levels.len());
        if let Some(level) = level
            && level >= count
        {
            return Err(RenderConfigError::UnknownQualityLevel { level, count });
        }
        self.quality.chosen = level;
        Ok(())
    }

    /// The quality level the renderers were last assembled at, `None` for
    /// the render pipeline settings' own.
    pub(crate) fn assembled_quality_level(&self) -> Option<usize> {
        self.quality.assembled
    }

    /// What to assemble the renderers from again, when the level set has
    /// changed since they last took one.
    pub(crate) fn pending_quality_switch(&self) -> Option<&RendererManifest> {
        if self.quality.chosen == self.quality.applied {
            return None;
        }
        self.quality.manifest.as_ref()
    }

    /// Take the level set as the renderers' own without assembling them
    /// again, when they already draw at the level it selects.
    pub(crate) fn settle_quality_switch(&mut self) {
        self.quality.applied = self.quality.chosen;
    }

    /// Keep the renderers at the level they were assembled at, and set back
    /// the level they took it from.
    pub(crate) fn cancel_quality_switch(&mut self) {
        self.quality.chosen = self.quality.applied;
    }
}
