mod mapping;
mod presentation;
mod sharing;
mod state;
mod validation;

pub(super) use presentation::PresentationBarrier;
pub(super) use sharing::{SharedImage, SharedReleases};
#[cfg(unix)]
pub(super) use sharing::{initial_barrier, release_barrier};
pub(super) use validation::{render_operation_flags, validate_render_pass_hazards};

use std::{cmp::Ordering, sync::Mutex};

use acacia_rhi::{
    AccessPlan, BufferAccess, BufferHandle, BufferRange, CommandPosition, CommandSite, CommandValidationError,
    RhiError, RhiResult, TextureAccess, TextureAspect, TextureHandle,
};
use ash::vk;

use self::{
    mapping::{AccessMapping, TextureMapping, buffer_mapping, texture_mapping},
    state::{BarrierRollback, BarrierState, ImageAspect, ImageState, ImageSubresource},
};
use super::{
    device::{VulkanDevice, lock},
    mappings,
};

#[derive(Debug, Default)]
pub(super) struct BarrierSchedule {
    pub batches: Vec<BarrierBatch>,
    pub presentations: Vec<PresentationBarrier>,
    pub shared: SharedReleases,
}

#[derive(Debug)]
pub(super) struct BarrierBatch {
    pub position: CommandPosition,
    pub source_stages: vk::PipelineStageFlags,
    /// Shared images taken from the external queue family, recorded before the batch.
    pub acquires: Vec<vk::ImageMemoryBarrier<'static>>,
    pub destination_stages: vk::PipelineStageFlags,
    pub buffers: Vec<vk::BufferMemoryBarrier<'static>>,
    pub images: Vec<vk::ImageMemoryBarrier<'static>>,
}

#[derive(Default)]
pub(super) struct BarrierStateStore {
    state: Mutex<BarrierState>,
}

pub(super) struct BarrierLowering<'a> {
    store: &'a BarrierStateStore,
    pub schedule: BarrierSchedule,
    rollback: BarrierRollback,
    committed: bool,
}

impl Drop for BarrierLowering<'_> {
    fn drop(&mut self) {
        if !self.committed {
            let mut state = lock(&self.store.state);
            std::mem::take(&mut self.rollback).restore(&mut state);
        }
    }
}

impl BarrierStateStore {
    // The submission recorder calls this while holding VulkanDevice::api_gate and keeps that gate
    // through queue submission. State is mutated in place and rolled back on failure or drop
    // before commit, so api_gate keeps state transitions in the single queue's total order.
    #[cfg(test)]
    pub fn lower(&self, plan: &AccessPlan, resources: &dyn BarrierResourceCatalog) -> RhiResult<BarrierLowering<'_>> {
        self.lower_with_video(plan, resources, &[])
    }

    pub fn lower_with_video(
        &self,
        plan: &AccessPlan,
        resources: &dyn BarrierResourceCatalog,
        video_ready: &[TextureHandle],
    ) -> RhiResult<BarrierLowering<'_>> {
        let mut rollback = BarrierRollback::default();
        let mut state = lock(&self.state);
        for &texture in video_ready {
            state.set_image(
                ImageSubresource {
                    texture,
                    aspect: ImageAspect::Color,
                    mip_level: 0,
                    array_layer: 0,
                },
                video_ready_image_state(),
                &mut rollback,
            );
        }
        let schedule = match lower_access_plan(plan, resources, &mut state, &mut rollback) {
            Ok(schedule) => schedule,
            Err(error) => {
                rollback.restore(&mut state);
                return Err(error);
            }
        };
        drop(state);
        Ok(BarrierLowering {
            store: self,
            schedule,
            rollback,
            committed: false,
        })
    }

    pub fn commit(&self, mut lowering: BarrierLowering<'_>) -> BarrierSchedule {
        lowering.committed = true;
        std::mem::take(&mut lowering.schedule)
    }

    pub fn remove_buffer(&self, buffer: BufferHandle) {
        lock(&self.state).remove_buffer(buffer);
    }

    pub fn remove_texture(&self, texture: TextureHandle) {
        lock(&self.state).remove_texture(texture);
    }
}

#[derive(Clone, Copy)]
pub(super) struct BarrierImage {
    value: vk::Image,
    aspects: vk::ImageAspectFlags,
    shared: Option<SharedImage>,
}

pub(super) trait BarrierResourceCatalog {
    fn barrier_buffer(&self, handle: BufferHandle) -> RhiResult<vk::Buffer>;
    fn barrier_image(&self, handle: TextureHandle) -> RhiResult<BarrierImage>;
}

impl BarrierResourceCatalog for VulkanDevice {
    fn barrier_buffer(&self, handle: BufferHandle) -> RhiResult<vk::Buffer> {
        Ok(lock(&self.buffers).get(handle)?.value)
    }

    fn barrier_image(&self, handle: TextureHandle) -> RhiResult<BarrierImage> {
        let textures = lock(&self.textures);
        let texture = textures.get(handle)?;
        Ok(BarrierImage {
            value: texture.value,
            aspects: mappings::image_aspects(texture.descriptor.format, TextureAspect::All),
            shared: texture.shared.as_ref().map(|shared| SharedImage {
                resting: shared.resting,
                queue_family: self.owner.queue_family_index(),
            }),
        })
    }
}

#[derive(Clone, Copy)]
struct BufferRequest {
    handle: BufferHandle,
    value: vk::Buffer,
    range: BufferRange,
    access: AccessMapping,
}

#[derive(Clone, Copy)]
struct ImageRequest {
    subresource: ImageSubresource,
    value: vk::Image,
    mapping: TextureMapping,
    shared: Option<SharedImage>,
}

fn lower_access_plan(
    plan: &AccessPlan,
    resources: &dyn BarrierResourceCatalog,
    state: &mut BarrierState,
    rollback: &mut BarrierRollback,
) -> RhiResult<BarrierSchedule> {
    let mut schedule = BarrierSchedule::default();
    let mut shared_uses = Vec::new();
    let mut buffer_index = 0;
    let mut texture_index = 0;
    while buffer_index < plan.buffers.len() || texture_index < plan.textures.len() {
        let position = next_position(plan, buffer_index, texture_index);
        let buffer_end = position_end(&plan.buffers, buffer_index, position, |access| access.position);
        let texture_end = position_end(&plan.textures, texture_index, position, |access| access.position);
        if let Some(batch) = lower_position(
            position,
            &plan.buffers[buffer_index..buffer_end],
            &plan.textures[texture_index..texture_end],
            resources,
            state,
            rollback,
            &mut shared_uses,
        )? {
            schedule.batches.push(batch);
        }
        buffer_index = buffer_end;
        texture_index = texture_end;
    }
    schedule.shared = sharing::release_all(&shared_uses, state, rollback);
    Ok(schedule)
}

fn next_position(plan: &AccessPlan, buffer_index: usize, texture_index: usize) -> CommandPosition {
    match (plan.buffers.get(buffer_index), plan.textures.get(texture_index)) {
        (Some(buffer), Some(texture)) => {
            if compare_positions(buffer.position, texture.position).is_gt() {
                texture.position
            } else {
                buffer.position
            }
        }
        (Some(buffer), None) => buffer.position,
        (None, Some(texture)) => texture.position,
        (None, None) => unreachable!("the lowering loop requires a remaining access"),
    }
}

fn position_end<T>(
    accesses: &[T],
    start: usize,
    position: CommandPosition,
    access_position: impl Fn(&T) -> CommandPosition,
) -> usize {
    let mut end = start;
    while end < accesses.len() && access_position(&accesses[end]) == position {
        end += 1;
    }
    end
}

fn lower_position(
    position: CommandPosition,
    buffers: &[BufferAccess],
    textures: &[TextureAccess],
    resources: &dyn BarrierResourceCatalog,
    state: &mut BarrierState,
    rollback: &mut BarrierRollback,
    shared_uses: &mut Vec<sharing::SharedUse>,
) -> RhiResult<Option<BarrierBatch>> {
    let buffer_requests = collect_buffer_requests(buffers, resources)?;
    let image_requests = collect_image_requests(position, textures, resources)?;
    let mut batch = BarrierBatch::new(position);

    let mut synchronized_buffers = Vec::with_capacity(buffer_requests.len());
    for request in &buffer_requests {
        let source = state.buffer_source(request.handle, request.range, request.access);
        if let Some(source) = source {
            batch.push_buffer(source, *request);
        }
        synchronized_buffers.push(source.is_some());
    }
    for (request, synchronized) in buffer_requests.iter().zip(synchronized_buffers) {
        if synchronized {
            state.clear_buffer_range(request.handle, request.range, rollback);
        }
    }
    for request in &buffer_requests {
        state.overlay_buffer_access(request.handle, request.range, request.access, rollback);
    }

    for request in &image_requests {
        let mut previous = state.image(request.subresource);
        if let (None, Some(shared)) = (previous, request.shared) {
            previous = Some(sharing::acquire_first_use(
                request.subresource.texture,
                request.value,
                shared,
                &mut batch.acquires,
                shared_uses,
                state,
                rollback,
            ));
        }
        let needs_barrier = previous.is_none_or(|previous| {
            previous.layout != request.mapping.layout || previous.access.conflicts_with(request.mapping.access)
        });
        if needs_barrier {
            batch.push_image(previous, *request);
        }
    }
    // Replacing rather than merging is only safe because no two distinct reading uses share a
    // layout, so an unsynchronized repeat read always carries the stages of the read it
    // replaces. `distinct_reading_uses_never_share_a_layout` holds that property in place.
    for request in image_requests {
        state.set_image(
            request.subresource,
            ImageState {
                access: request.mapping.access,
                layout: request.mapping.layout,
            },
            rollback,
        );
    }

    Ok((!batch.buffers.is_empty() || !batch.images.is_empty() || !batch.acquires.is_empty()).then_some(batch))
}

fn collect_buffer_requests(
    accesses: &[BufferAccess],
    resources: &dyn BarrierResourceCatalog,
) -> RhiResult<Vec<BufferRequest>> {
    let mut requests: Vec<BufferRequest> = Vec::new();
    for access in accesses {
        let mapping = buffer_mapping(access.usage);
        if let Some(request) = requests
            .iter_mut()
            .find(|request| request.handle == access.buffer && request.range == access.range)
        {
            request.access = request.access.merged(mapping);
            continue;
        }
        requests.push(BufferRequest {
            handle: access.buffer,
            value: resources.barrier_buffer(access.buffer)?,
            range: access.range,
            access: mapping,
        });
    }
    Ok(requests)
}

fn collect_image_requests(
    position: CommandPosition,
    accesses: &[TextureAccess],
    resources: &dyn BarrierResourceCatalog,
) -> RhiResult<Vec<ImageRequest>> {
    let mut requests: Vec<ImageRequest> = Vec::new();
    for access in accesses {
        let image = resources.barrier_image(access.texture)?;
        let aspects = selected_aspects(access.aspect, image.aspects);
        if aspects.is_empty() {
            return Err(invalid_access(
                position,
                CommandValidationError::TextureAccessAspectAbsent { aspect: access.aspect },
            ));
        }
        let mip_end = access
            .range
            .base_mip_level
            .checked_add(access.range.mip_level_count)
            .ok_or_else(|| {
                invalid_access(
                    position,
                    CommandValidationError::SubresourceRangeOverflow { range: access.range },
                )
            })?;
        let layer_end = access
            .range
            .base_array_layer
            .checked_add(access.range.array_layer_count)
            .ok_or_else(|| {
                invalid_access(
                    position,
                    CommandValidationError::SubresourceRangeOverflow { range: access.range },
                )
            })?;
        for aspect in [ImageAspect::Color, ImageAspect::Depth, ImageAspect::Stencil] {
            if !aspects.contains(aspect.flag()) {
                continue;
            }
            for mip_level in access.range.base_mip_level..mip_end {
                for array_layer in access.range.base_array_layer..layer_end {
                    add_image_request(
                        position,
                        &mut requests,
                        ImageRequest {
                            subresource: ImageSubresource {
                                texture: access.texture,
                                aspect,
                                mip_level,
                                array_layer,
                            },
                            value: image.value,
                            mapping: texture_mapping(access.usage, aspect),
                            shared: image.shared,
                        },
                    )?;
                }
            }
        }
    }
    Ok(requests)
}

fn add_image_request(
    position: CommandPosition,
    requests: &mut Vec<ImageRequest>,
    request: ImageRequest,
) -> RhiResult<()> {
    let Some(existing) = requests
        .iter_mut()
        .find(|existing| existing.subresource == request.subresource)
    else {
        requests.push(request);
        return Ok(());
    };
    if existing.mapping.layout != request.mapping.layout {
        return Err(invalid_access(
            position,
            CommandValidationError::ConflictingSubresourceLayouts {
                texture: request.subresource.texture,
                mip_level: request.subresource.mip_level,
                array_layer: request.subresource.array_layer,
            },
        ));
    }
    existing.mapping.access = existing.mapping.access.merged(request.mapping.access);
    Ok(())
}

fn selected_aspects(aspect: TextureAspect, available: vk::ImageAspectFlags) -> vk::ImageAspectFlags {
    match aspect {
        // The planes of a non-disjoint image share one layout, and Vulkan
        // takes only the colour aspect in its barriers.
        TextureAspect::All | TextureAspect::Plane0 | TextureAspect::Plane1 => available,
        TextureAspect::DepthOnly => available & vk::ImageAspectFlags::DEPTH,
        TextureAspect::StencilOnly => available & vk::ImageAspectFlags::STENCIL,
    }
}

fn invalid_access(position: CommandPosition, reason: CommandValidationError) -> RhiError {
    RhiError::InvalidCommand {
        operation: position.operation,
        command: match position.site {
            CommandSite::Command(command) => Some(command),
            CommandSite::PassBegin | CommandSite::PassEnd => None,
        },
        pass: None,
        reason,
    }
}

impl BarrierBatch {
    fn new(position: CommandPosition) -> Self {
        Self {
            position,
            source_stages: vk::PipelineStageFlags::empty(),
            destination_stages: vk::PipelineStageFlags::empty(),
            buffers: Vec::new(),
            images: Vec::new(),
            acquires: Vec::new(),
        }
    }

    fn push_buffer(&mut self, source: AccessMapping, request: BufferRequest) {
        self.source_stages |= source.stages;
        self.destination_stages |= request.access.stages;
        let barrier = vk::BufferMemoryBarrier::default()
            .src_access_mask(source.access)
            .dst_access_mask(request.access.access)
            .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .buffer(request.value)
            .offset(request.range.offset)
            .size(request.range.size.unwrap_or(vk::WHOLE_SIZE));
        if !merge_buffer_barrier(&mut self.buffers, barrier) {
            self.buffers.push(barrier);
        }
    }

    fn push_image(&mut self, previous: Option<ImageState>, request: ImageRequest) {
        let (source_stages, source_access, old_layout) = previous.map_or(
            (
                vk::PipelineStageFlags::TOP_OF_PIPE,
                vk::AccessFlags::empty(),
                vk::ImageLayout::UNDEFINED,
            ),
            |previous| (previous.access.stages, previous.access.access, previous.layout),
        );
        self.source_stages |= source_stages;
        self.destination_stages |= request.mapping.access.stages;
        let barrier = vk::ImageMemoryBarrier::default()
            .src_access_mask(source_access)
            .dst_access_mask(request.mapping.access.access)
            .old_layout(old_layout)
            .new_layout(request.mapping.layout)
            .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .image(request.value)
            .subresource_range(vk::ImageSubresourceRange {
                aspect_mask: request.subresource.aspect.flag(),
                base_mip_level: request.subresource.mip_level,
                level_count: 1,
                base_array_layer: request.subresource.array_layer,
                layer_count: 1,
            });
        if !merge_image_barrier(&mut self.images, barrier) {
            self.images.push(barrier);
        }
    }
}

fn merge_buffer_barrier(
    barriers: &mut [vk::BufferMemoryBarrier<'static>],
    next: vk::BufferMemoryBarrier<'static>,
) -> bool {
    let Some(previous) = barriers.last_mut() else {
        return false;
    };
    if previous.src_access_mask != next.src_access_mask
        || previous.dst_access_mask != next.dst_access_mask
        || previous.src_queue_family_index != next.src_queue_family_index
        || previous.dst_queue_family_index != next.dst_queue_family_index
        || previous.buffer != next.buffer
    {
        return false;
    }
    if previous.offset == next.offset && previous.size == next.size {
        return true;
    }
    if previous.size != vk::WHOLE_SIZE
        && next.size != vk::WHOLE_SIZE
        && previous.offset.checked_add(previous.size) == Some(next.offset)
    {
        previous.size = previous.size.saturating_add(next.size);
        return true;
    }
    false
}

fn merge_image_barrier(
    barriers: &mut [vk::ImageMemoryBarrier<'static>],
    next: vk::ImageMemoryBarrier<'static>,
) -> bool {
    let Some(previous) = barriers.last_mut() else {
        return false;
    };
    if previous.src_access_mask != next.src_access_mask
        || previous.dst_access_mask != next.dst_access_mask
        || previous.old_layout != next.old_layout
        || previous.new_layout != next.new_layout
        || previous.src_queue_family_index != next.src_queue_family_index
        || previous.dst_queue_family_index != next.dst_queue_family_index
        || previous.image != next.image
        || previous.subresource_range.aspect_mask != next.subresource_range.aspect_mask
    {
        return false;
    }
    let previous_range = &mut previous.subresource_range;
    let next_range = next.subresource_range;
    if previous_range.base_mip_level == next_range.base_mip_level
        && previous_range.level_count == next_range.level_count
        && previous_range.base_array_layer.checked_add(previous_range.layer_count) == Some(next_range.base_array_layer)
    {
        previous_range.layer_count = previous_range.layer_count.saturating_add(next_range.layer_count);
        return true;
    }
    if previous_range.base_array_layer == next_range.base_array_layer
        && previous_range.layer_count == next_range.layer_count
        && previous_range.base_mip_level.checked_add(previous_range.level_count) == Some(next_range.base_mip_level)
    {
        previous_range.level_count = previous_range.level_count.saturating_add(next_range.level_count);
        return true;
    }
    false
}

fn compare_positions(left: CommandPosition, right: CommandPosition) -> Ordering {
    left.operation
        .cmp(&right.operation)
        .then_with(|| site_key(left.site).cmp(&site_key(right.site)))
}

fn site_key(site: CommandSite) -> (u8, usize) {
    match site {
        CommandSite::PassBegin => (0, 0),
        CommandSite::Command(command) => (1, command),
        CommandSite::PassEnd => (2, 0),
    }
}

#[cfg(test)]
#[path = "../../tests/vulkan/barriers/mod.rs"]
mod tests;

fn video_ready_image_state() -> ImageState {
    ImageState {
        layout: vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
        access: AccessMapping {
            stages: super::video_sync::video_sample_stages(),
            access: super::video_sync::video_sample_access(),
            reads: true,
            writes: false,
        },
    }
}
