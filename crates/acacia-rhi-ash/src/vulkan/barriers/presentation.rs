use acacia_rhi::{RhiResult, TextureHandle};
use ash::vk;

use super::super::surface_types::SurfaceFrameSynchronization;
use super::{
    BarrierLowering, BarrierResourceCatalog,
    mapping::AccessMapping,
    state::{ImageAspect, ImageState, ImageSubresource},
};

#[derive(Debug)]
pub(in super::super) struct PresentationBarrier {
    pub texture: TextureHandle,
    pub source_stages: vk::PipelineStageFlags,
    pub image: vk::ImageMemoryBarrier<'static>,
}

impl BarrierLowering<'_> {
    pub fn finish_surface(
        &mut self,
        synchronization: SurfaceFrameSynchronization,
        resources: &dyn BarrierResourceCatalog,
    ) -> RhiResult<()> {
        let subresource = ImageSubresource {
            texture: synchronization.texture,
            aspect: ImageAspect::Color,
            mip_level: 0,
            array_layer: 0,
        };
        let image_handle = resources.barrier_image(synchronization.texture)?.value;
        let mut state = super::super::device::lock(&self.store.state);
        let previous = state.image(subresource);
        let source_stages = previous.map_or(vk::PipelineStageFlags::TOP_OF_PIPE, |previous| previous.access.stages);
        let image = vk::ImageMemoryBarrier::default()
            .src_access_mask(previous.map_or(vk::AccessFlags::empty(), |previous| previous.access.access))
            .dst_access_mask(vk::AccessFlags::empty())
            .old_layout(previous.map_or(vk::ImageLayout::UNDEFINED, |previous| previous.layout))
            .new_layout(synchronization.required_final_layout)
            .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .image(image_handle)
            .subresource_range(vk::ImageSubresourceRange {
                aspect_mask: vk::ImageAspectFlags::COLOR,
                base_mip_level: 0,
                level_count: 1,
                base_array_layer: 0,
                layer_count: 1,
            });
        self.schedule.presentations.push(PresentationBarrier {
            texture: synchronization.texture,
            source_stages,
            image,
        });
        state.set_image(
            subresource,
            ImageState {
                layout: synchronization.required_final_layout,
                access: AccessMapping {
                    stages: vk::PipelineStageFlags::BOTTOM_OF_PIPE,
                    access: vk::AccessFlags::empty(),
                    reads: false,
                    writes: false,
                },
            },
            &mut self.rollback,
        );
        Ok(())
    }
}
