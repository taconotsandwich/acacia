use std::collections::HashMap;

use acacia_rhi::{BufferHandle, BufferRange, TextureHandle};
use ash::vk;

use super::mapping::AccessMapping;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum ImageAspect {
    Color,
    Depth,
    Stencil,
}

impl ImageAspect {
    pub fn flag(self) -> vk::ImageAspectFlags {
        match self {
            Self::Color => vk::ImageAspectFlags::COLOR,
            Self::Depth => vk::ImageAspectFlags::DEPTH,
            Self::Stencil => vk::ImageAspectFlags::STENCIL,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct ImageSubresource {
    pub texture: TextureHandle,
    pub aspect: ImageAspect,
    pub mip_level: u32,
    pub array_layer: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ImageState {
    pub access: AccessMapping,
    pub layout: vk::ImageLayout,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct BufferRegion {
    start: u64,
    end: u64,
    access: AccessMapping,
}

#[derive(Default)]
pub(super) struct BarrierRollback {
    buffers: HashMap<BufferHandle, Option<Vec<BufferRegion>>>,
    images: Vec<(ImageSubresource, Option<ImageState>)>,
}

impl BarrierRollback {
    fn snapshot_buffer(&mut self, buffers: &HashMap<BufferHandle, Vec<BufferRegion>>, buffer: BufferHandle) {
        self.buffers
            .entry(buffer)
            .or_insert_with(|| buffers.get(&buffer).cloned());
    }

    pub fn restore(self, state: &mut BarrierState) {
        for (subresource, previous) in self.images.into_iter().rev() {
            match previous {
                Some(previous) => {
                    state.images.insert(subresource, previous);
                }
                None => {
                    state.images.remove(&subresource);
                }
            }
        }
        for (buffer, previous) in self.buffers {
            match previous {
                Some(regions) => {
                    state.buffers.insert(buffer, regions);
                }
                None => {
                    state.buffers.remove(&buffer);
                }
            }
        }
    }
}

#[derive(Default)]
pub(super) struct BarrierState {
    buffers: HashMap<BufferHandle, Vec<BufferRegion>>,
    images: HashMap<ImageSubresource, ImageState>,
}

impl BarrierState {
    pub fn buffer_source(
        &self,
        buffer: BufferHandle,
        range: BufferRange,
        next: AccessMapping,
    ) -> Option<AccessMapping> {
        let (start, end) = range_bounds(range);
        self.buffers.get(&buffer).and_then(|regions| {
            let conflicts = regions
                .iter()
                .any(|region| overlaps(start, end, region.start, region.end) && region.access.conflicts_with(next));
            if !conflicts {
                return None;
            }
            regions
                .iter()
                .filter(|region| overlaps(start, end, region.start, region.end))
                .map(|region| region.access)
                .reduce(AccessMapping::merged)
        })
    }

    pub fn clear_buffer_range(&mut self, buffer: BufferHandle, range: BufferRange, rollback: &mut BarrierRollback) {
        let (start, end) = range_bounds(range);
        if !self.buffers.contains_key(&buffer) {
            return;
        }
        rollback.snapshot_buffer(&self.buffers, buffer);
        let regions = self.buffers.get_mut(&buffer).expect("buffer presence was checked");
        let mut retained = Vec::with_capacity(regions.len() + 1);
        for region in regions.drain(..) {
            if !overlaps(start, end, region.start, region.end) {
                retained.push(region);
                continue;
            }
            if region.start < start {
                retained.push(BufferRegion { end: start, ..region });
            }
            if end < region.end {
                retained.push(BufferRegion { start: end, ..region });
            }
        }
        *regions = retained;
    }

    pub fn overlay_buffer_access(
        &mut self,
        buffer: BufferHandle,
        range: BufferRange,
        access: AccessMapping,
        rollback: &mut BarrierRollback,
    ) {
        let (start, end) = range_bounds(range);
        if start == end {
            return;
        }
        rollback.snapshot_buffer(&self.buffers, buffer);
        let regions = self.buffers.entry(buffer).or_default();
        let mut boundaries = vec![start, end];
        for region in regions.iter() {
            if overlaps(start, end, region.start, region.end) {
                boundaries.push(region.start.max(start));
                boundaries.push(region.end.min(end));
            }
        }
        boundaries.sort_unstable();
        boundaries.dedup();

        let mut combined = Vec::with_capacity(regions.len() + boundaries.len());
        for region in regions.iter().copied() {
            if !overlaps(start, end, region.start, region.end) {
                combined.push(region);
            } else {
                if region.start < start {
                    combined.push(BufferRegion { end: start, ..region });
                }
                if end < region.end {
                    combined.push(BufferRegion { start: end, ..region });
                }
            }
        }
        for pair in boundaries.windows(2) {
            let segment_start = pair[0];
            let segment_end = pair[1];
            if segment_start == segment_end {
                continue;
            }
            let prior = regions
                .iter()
                .find(|region| region.start <= segment_start && segment_end <= region.end)
                .map(|region| region.access);
            combined.push(BufferRegion {
                start: segment_start,
                end: segment_end,
                access: prior.map_or(access, |prior| prior.merged(access)),
            });
        }
        combined.sort_unstable_by_key(|region| region.start);
        *regions = coalesce_regions(combined);
    }

    pub fn image(&self, subresource: ImageSubresource) -> Option<ImageState> {
        self.images.get(&subresource).copied()
    }

    pub fn set_image(&mut self, subresource: ImageSubresource, state: ImageState, rollback: &mut BarrierRollback) {
        let previous = self.images.insert(subresource, state);
        rollback.images.push((subresource, previous));
    }

    pub fn remove_buffer(&mut self, buffer: BufferHandle) {
        self.buffers.remove(&buffer);
    }

    pub fn remove_texture(&mut self, texture: TextureHandle) {
        self.images.retain(|subresource, _state| subresource.texture != texture);
    }

    pub fn remove_texture_recorded(&mut self, texture: TextureHandle, rollback: &mut BarrierRollback) {
        self.images.retain(|subresource, state| {
            if subresource.texture == texture {
                rollback.images.push((*subresource, Some(*state)));
                false
            } else {
                true
            }
        });
    }
}

pub(super) fn range_bounds(range: BufferRange) -> (u64, u64) {
    let end = range.size.map_or(u64::MAX, |size| range.offset.saturating_add(size));
    (range.offset, end)
}

pub(super) fn overlaps(left_start: u64, left_end: u64, right_start: u64, right_end: u64) -> bool {
    left_start < right_end && right_start < left_end
}

fn coalesce_regions(regions: Vec<BufferRegion>) -> Vec<BufferRegion> {
    let mut coalesced: Vec<BufferRegion> = Vec::with_capacity(regions.len());
    for region in regions {
        if let Some(previous) = coalesced.last_mut()
            && previous.end == region.start
            && previous.access == region.access
        {
            previous.end = region.end;
            continue;
        }
        coalesced.push(region);
    }
    coalesced
}

#[cfg(test)]
#[path = "../../tests/vulkan/barriers/state/mod.rs"]
mod tests;
