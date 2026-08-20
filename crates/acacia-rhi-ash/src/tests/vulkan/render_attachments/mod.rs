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
