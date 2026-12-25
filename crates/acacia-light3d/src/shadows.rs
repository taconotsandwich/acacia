//! `Shadows`, the shadow options a game sets at runtime, such as from its
//! options menu, over the shadow settings of the renderer its 3D cameras
//! draw with. The engine saves none of them.

use acacia_ecs::Resource;

use crate::shadow::{MAX_CASCADES, ShadowFilter, ShadowQuality};

/// A shadow option a [`Shadows`] setter refuses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ShadowsError {
    #[error("atlas size must be at least 1, found {atlas_size}")]
    InvalidAtlasSize { atlas_size: u32 },
    #[error("cascade count must be from 1 to {max}, found {cascade_count}", max = MAX_CASCADES)]
    InvalidCascadeCount { cascade_count: u32 },
}

/// The shadow options the 3D cameras draw with whose renderer has the
/// shadow feature on; 2D lights and renderers without it are untouched. An
/// option left `None` is the renderer's setting; one that is set replaces
/// it, from the start of the next frame, under each camera's own overrides.
/// A quality fills only the settings the renderer leaves unset, as the
/// renderer's own quality does.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Shadows {
    quality: Option<ShadowQuality>,
    atlas_size: Option<u32>,
    cascade_count: Option<u32>,
    filter: Option<ShadowFilter>,
}

impl Resource for Shadows {}

impl Shadows {
    /// The shadow quality, or `None` for the renderer's.
    pub fn quality(&self) -> Option<ShadowQuality> {
        self.quality
    }

    /// Draw shadows at `quality`, or at the renderer's for `None`.
    pub fn set_quality(&mut self, quality: Option<ShadowQuality>) {
        crate::engine::apply_set_shadows_quality(self, quality);
    }

    /// The width and height in texels of the shadow atlas, or `None` for the
    /// renderer's.
    pub fn atlas_size(&self) -> Option<u32> {
        self.atlas_size
    }

    /// Draw shadows into an atlas `atlas_size` texels wide and high, or the
    /// renderer's for `None`. A size past the widest texture the device
    /// draws is drawn at that width, and the getter keeps the size set.
    /// Refuses a size of 0.
    pub fn set_atlas_size(&mut self, atlas_size: Option<u32>) -> Result<(), ShadowsError> {
        let atlas_size = crate::engine::check_set_shadows_atlas_size(self, atlas_size)?;
        crate::engine::apply_set_shadows_atlas_size(self, atlas_size);
        Ok(())
    }

    /// How many cascades the directional shadows split the view into, or
    /// `None` for the renderer's.
    pub fn cascade_count(&self) -> Option<u32> {
        self.cascade_count
    }

    /// Split the directional shadows into `cascade_count` cascades, or the
    /// renderer's for `None`. Refuses a count outside 1 to 4.
    pub fn set_cascade_count(&mut self, cascade_count: Option<u32>) -> Result<(), ShadowsError> {
        let cascade_count = crate::engine::check_set_shadows_cascade_count(self, cascade_count)?;
        crate::engine::apply_set_shadows_cascade_count(self, cascade_count);
        Ok(())
    }

    /// How shadow maps are filtered, or `None` for the renderer's filter.
    pub fn filter(&self) -> Option<ShadowFilter> {
        self.filter
    }

    /// Filter shadow maps with `filter`, or with the renderer's for `None`.
    pub fn set_filter(&mut self, filter: Option<ShadowFilter>) {
        crate::engine::apply_set_shadows_filter(self, filter);
    }
}

pub(crate) fn check_atlas_size(atlas_size: Option<u32>) -> Result<Option<u32>, ShadowsError> {
    match atlas_size {
        Some(0) => Err(ShadowsError::InvalidAtlasSize { atlas_size: 0 }),
        size => Ok(size),
    }
}

pub(crate) fn check_cascade_count(cascade_count: Option<u32>) -> Result<Option<u32>, ShadowsError> {
    match cascade_count {
        Some(count) if count == 0 || count as usize > MAX_CASCADES => {
            Err(ShadowsError::InvalidCascadeCount { cascade_count: count })
        }
        count => Ok(count),
    }
}

pub(crate) fn set_quality(target: &mut Shadows, quality: Option<ShadowQuality>) {
    target.quality = quality;
}

pub(crate) fn set_atlas_size(target: &mut Shadows, atlas_size: Option<u32>) {
    target.atlas_size = atlas_size;
}

pub(crate) fn set_cascade_count(target: &mut Shadows, cascade_count: Option<u32>) {
    target.cascade_count = cascade_count;
}

pub(crate) fn set_filter(target: &mut Shadows, filter: Option<ShadowFilter>) {
    target.filter = filter;
}

#[cfg(test)]
#[path = "tests/shadows/mod.rs"]
mod tests;
