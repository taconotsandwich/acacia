use acacia_rhi::{
    AttachmentOps, Color, LoadOp, RenderPassDescriptor, RhiResult, StoreOp, TextureAspect,
    TextureSampleClass,
};
use ash::vk;

use super::{
    device::VulkanDevice, resources::NativeTextureView, submission_lifetime::RecordingResources,
};

pub(super) struct PreparedRendering {
    pub colors: Vec<vk::RenderingAttachmentInfo<'static>>,
    pub depth: Option<vk::RenderingAttachmentInfo<'static>>,
    pub stencil: Option<vk::RenderingAttachmentInfo<'static>>,
    pub render_area: vk::Rect2D,
    pub layer_count: u32,
    pub view_mask: u32,
}

impl PreparedRendering {
    pub fn new(
        device: &VulkanDevice,
        resources: &mut RecordingResources,
        descriptor: &RenderPassDescriptor,
    ) -> RhiResult<Self> {
        let mut extent = None;
        let mut layer_count = None;
        let mut colors = Vec::with_capacity(descriptor.color_attachments.len());
        for attachment in &descriptor.color_attachments {
            let Some(attachment) = attachment else {
                colors.push(vk::RenderingAttachmentInfo::default());
                continue;
            };
            let view = resources.retain_texture_view(device, attachment.view)?;
            remember_dimensions(&mut extent, &mut layer_count, &view);
            let sample_class = view.format.sample_class(view.aspect);
            let clear = color_clear_value(attachment.ops.load, sample_class);
            let mut native = attachment_info(
                view.value,
                vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
                attachment.ops,
                clear,
            );
            if let Some(handle) = attachment.resolve_target {
                let resolve = resources.retain_texture_view(device, handle)?;
                native = native
                    .resolve_mode(color_resolve_mode(sample_class))
                    .resolve_image_view(resolve.value)
                    .resolve_image_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL);
            }
            colors.push(native);
        }

        let mut depth = None;
        let mut stencil = None;
        if let Some(attachment) = descriptor.depth_stencil_attachment {
            let view = resources.retain_texture_view(device, attachment.view)?;
            remember_dimensions(&mut extent, &mut layer_count, &view);
            let selected_depth =
                view.format.has_depth_aspect() && view.aspect != TextureAspect::StencilOnly;
            let selected_stencil =
                view.format.has_stencil_aspect() && view.aspect != TextureAspect::DepthOnly;
            if selected_depth {
                depth = Some(match attachment.depth_ops {
                    Some(ops) => attachment_info(
                        view.value,
                        vk::ImageLayout::DEPTH_ATTACHMENT_OPTIMAL,
                        ops,
                        depth_clear_value(ops.load),
                    ),
                    None => read_only_attachment_info(
                        view.value,
                        vk::ImageLayout::DEPTH_READ_ONLY_OPTIMAL,
                    ),
                });
            }
            if selected_stencil {
                stencil = Some(match attachment.stencil_ops {
                    Some(ops) => attachment_info(
                        view.value,
                        vk::ImageLayout::STENCIL_ATTACHMENT_OPTIMAL,
                        ops,
                        stencil_clear_value(ops.load),
                    ),
                    None => read_only_attachment_info(
                        view.value,
                        vk::ImageLayout::STENCIL_READ_ONLY_OPTIMAL,
                    ),
                });
            }
        }

        let extent = extent.expect("core validation requires a render attachment");
        Ok(Self {
            colors,
            depth,
            stencil,
            render_area: vk::Rect2D {
                offset: vk::Offset2D { x: 0, y: 0 },
                extent,
            },
            layer_count: layer_count.expect("the render attachment has a layer count"),
            view_mask: descriptor.multiview_mask.unwrap_or(0),
        })
    }
}

fn remember_dimensions(
    extent: &mut Option<vk::Extent2D>,
    layer_count: &mut Option<u32>,
    view: &NativeTextureView,
) {
    extent.get_or_insert(vk::Extent2D {
        width: (view.texture_descriptor.size.width >> view.base_mip_level).max(1),
        height: (view.texture_descriptor.size.height >> view.base_mip_level).max(1),
    });
    layer_count.get_or_insert(view.array_layer_count);
}

fn attachment_info<T: Copy>(
    view: vk::ImageView,
    layout: vk::ImageLayout,
    ops: AttachmentOps<T>,
    clear: vk::ClearValue,
) -> vk::RenderingAttachmentInfo<'static> {
    vk::RenderingAttachmentInfo::default()
        .image_view(view)
        .image_layout(layout)
        .load_op(load_op(ops.load))
        .store_op(store_op(ops.store))
        .clear_value(clear)
}

fn read_only_attachment_info(
    view: vk::ImageView,
    layout: vk::ImageLayout,
) -> vk::RenderingAttachmentInfo<'static> {
    vk::RenderingAttachmentInfo::default()
        .image_view(view)
        .image_layout(layout)
        .load_op(vk::AttachmentLoadOp::LOAD)
        .store_op(vk::AttachmentStoreOp::NONE)
}

pub(super) const fn load_op<T: Copy>(value: LoadOp<T>) -> vk::AttachmentLoadOp {
    match value {
        LoadOp::Load => vk::AttachmentLoadOp::LOAD,
        LoadOp::Clear(_) => vk::AttachmentLoadOp::CLEAR,
    }
}

pub(super) const fn store_op(value: StoreOp) -> vk::AttachmentStoreOp {
    match value {
        StoreOp::Store => vk::AttachmentStoreOp::STORE,
        StoreOp::Discard => vk::AttachmentStoreOp::DONT_CARE,
    }
}

fn color_resolve_mode(sample_class: Option<TextureSampleClass>) -> vk::ResolveModeFlags {
    match sample_class.expect("core validation requires a color attachment sample class") {
        TextureSampleClass::Uint | TextureSampleClass::Sint => vk::ResolveModeFlags::SAMPLE_ZERO,
        TextureSampleClass::Float => vk::ResolveModeFlags::AVERAGE,
        TextureSampleClass::Depth => {
            unreachable!("core validation excludes depth formats from color attachments")
        }
    }
}

fn color_clear_value(
    load: LoadOp<Color>,
    sample_class: Option<TextureSampleClass>,
) -> vk::ClearValue {
    let LoadOp::Clear(color) = load else {
        return vk::ClearValue::default();
    };
    match sample_class.expect("core validation requires a color attachment sample class") {
        TextureSampleClass::Uint => vk::ClearValue {
            color: vk::ClearColorValue {
                uint32: [
                    color.r as u32,
                    color.g as u32,
                    color.b as u32,
                    color.a as u32,
                ],
            },
        },
        TextureSampleClass::Sint => vk::ClearValue {
            color: vk::ClearColorValue {
                int32: [
                    color.r as i32,
                    color.g as i32,
                    color.b as i32,
                    color.a as i32,
                ],
            },
        },
        TextureSampleClass::Float => vk::ClearValue {
            color: vk::ClearColorValue {
                float32: [
                    color.r as f32,
                    color.g as f32,
                    color.b as f32,
                    color.a as f32,
                ],
            },
        },
        TextureSampleClass::Depth => {
            unreachable!("core validation excludes depth formats from color attachments")
        }
    }
}

fn depth_clear_value(load: LoadOp<f32>) -> vk::ClearValue {
    vk::ClearValue {
        depth_stencil: vk::ClearDepthStencilValue {
            depth: match load {
                LoadOp::Load => 0.0,
                LoadOp::Clear(value) => value,
            },
            stencil: 0,
        },
    }
}

fn stencil_clear_value(load: LoadOp<u32>) -> vk::ClearValue {
    vk::ClearValue {
        depth_stencil: vk::ClearDepthStencilValue {
            depth: 0.0,
            stencil: match load {
                LoadOp::Load => 0,
                LoadOp::Clear(value) => value,
            },
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attachment_operations_preserve_load_clear_store_and_discard_meanings() {
        assert_eq!(load_op(LoadOp::<u32>::Load), vk::AttachmentLoadOp::LOAD);
        assert_eq!(load_op(LoadOp::Clear(7_u32)), vk::AttachmentLoadOp::CLEAR);
        assert_eq!(store_op(StoreOp::Store), vk::AttachmentStoreOp::STORE);
        assert_eq!(store_op(StoreOp::Discard), vk::AttachmentStoreOp::DONT_CARE);
    }

    #[test]
    fn color_resolves_average_float_samples_and_select_the_first_integer_sample() {
        assert_eq!(
            color_resolve_mode(Some(TextureSampleClass::Float)),
            vk::ResolveModeFlags::AVERAGE
        );
        assert_eq!(
            color_resolve_mode(Some(TextureSampleClass::Uint)),
            vk::ResolveModeFlags::SAMPLE_ZERO
        );
        assert_eq!(
            color_resolve_mode(Some(TextureSampleClass::Sint)),
            vk::ResolveModeFlags::SAMPLE_ZERO
        );
    }

    #[test]
    fn read_only_depth_stencil_aspects_load_without_storing() {
        let attachment = read_only_attachment_info(
            vk::ImageView::null(),
            vk::ImageLayout::DEPTH_READ_ONLY_OPTIMAL,
        );
        assert_eq!(attachment.load_op, vk::AttachmentLoadOp::LOAD);
        assert_eq!(attachment.store_op, vk::AttachmentStoreOp::NONE);
        assert_eq!(
            attachment.image_layout,
            vk::ImageLayout::DEPTH_READ_ONLY_OPTIMAL
        );
        let stencil = read_only_attachment_info(
            vk::ImageView::null(),
            vk::ImageLayout::STENCIL_READ_ONLY_OPTIMAL,
        );
        assert_eq!(stencil.load_op, vk::AttachmentLoadOp::LOAD);
        assert_eq!(stencil.store_op, vk::AttachmentStoreOp::NONE);
        assert_eq!(
            stencil.image_layout,
            vk::ImageLayout::STENCIL_READ_ONLY_OPTIMAL
        );
    }
}
