use crate::{
    access::{
        collect_access_plan, CommandPosition, CommandSite, TextureAccess, TextureSubresourceRange,
        TextureUse,
    },
    AttachmentOps, Color, ColorAttachment, DepthStencilAttachment, Extent3d, LoadOp, StoreOp,
    TextureAspect, TextureFormat, TextureHandle, TextureViewDimension, TextureViewHandle,
};

use super::support::{
    render, render_pass_descriptor, submission, texture_descriptor, texture_view, FakeCatalog,
};

#[test]
fn color_load_role_is_held_across_the_pass_regardless_of_store() {
    let mut catalog = FakeCatalog::new();
    let range = TextureSubresourceRange {
        base_mip_level: 0,
        mip_level_count: 1,
        base_array_layer: 2,
        array_layer_count: 3,
    };
    let (texture, view) = add_view(
        &mut catalog,
        TextureFormat::Rgba8Unorm,
        TextureAspect::All,
        range,
        1,
    );
    let cases = [
        (
            LoadOp::Load,
            StoreOp::Store,
            TextureUse::ColorAttachmentReadWrite,
        ),
        (
            LoadOp::Load,
            StoreOp::Discard,
            TextureUse::ColorAttachmentReadWrite,
        ),
        (
            LoadOp::Clear(Color::BLACK),
            StoreOp::Store,
            TextureUse::ColorAttachmentWrite,
        ),
        (
            LoadOp::Clear(Color::BLACK),
            StoreOp::Discard,
            TextureUse::ColorAttachmentWrite,
        ),
    ];

    for (load, store, usage) in cases {
        let descriptor = render_pass_descriptor(
            vec![Some(ColorAttachment {
                view,
                resolve_target: None,
                ops: AttachmentOps { load, store },
            })],
            None,
        );
        let plan = collect_access_plan(&submission(vec![render(descriptor, Vec::new())]), &catalog)
            .expect("color attachment accesses resolve");

        assert!(plan.buffers.is_empty());
        assert_eq!(
            plan.textures,
            vec![
                access(
                    CommandSite::PassBegin,
                    texture,
                    range,
                    TextureAspect::All,
                    usage,
                ),
                access(
                    CommandSite::PassEnd,
                    texture,
                    range,
                    TextureAspect::All,
                    usage,
                ),
            ],
            "load {load:?}, store {store:?}",
        );
    }
}

#[test]
fn resolve_target_is_written_only_at_pass_end() {
    let mut catalog = FakeCatalog::new();
    let source_range = TextureSubresourceRange {
        base_mip_level: 0,
        mip_level_count: 1,
        base_array_layer: 1,
        array_layer_count: 2,
    };
    let target_range = TextureSubresourceRange {
        base_mip_level: 0,
        mip_level_count: 1,
        base_array_layer: 4,
        array_layer_count: 2,
    };
    let (source_texture, source_view) = add_view(
        &mut catalog,
        TextureFormat::Rgba8Unorm,
        TextureAspect::All,
        source_range,
        4,
    );
    let (target_texture, target_view) = add_view(
        &mut catalog,
        TextureFormat::Rgba8Unorm,
        TextureAspect::All,
        target_range,
        1,
    );
    let descriptor = render_pass_descriptor(
        vec![Some(ColorAttachment {
            view: source_view,
            resolve_target: Some(target_view),
            ops: AttachmentOps {
                load: LoadOp::Clear(Color::BLACK),
                store: StoreOp::Discard,
            },
        })],
        None,
    );

    let plan = collect_access_plan(&submission(vec![render(descriptor, Vec::new())]), &catalog)
        .expect("resolve attachment accesses resolve");

    assert!(plan.buffers.is_empty());
    assert_eq!(
        plan.textures,
        vec![
            access(
                CommandSite::PassBegin,
                source_texture,
                source_range,
                TextureAspect::All,
                TextureUse::ColorAttachmentWrite,
            ),
            access(
                CommandSite::PassEnd,
                source_texture,
                source_range,
                TextureAspect::All,
                TextureUse::ColorAttachmentWrite,
            ),
            access(
                CommandSite::PassEnd,
                target_texture,
                target_range,
                TextureAspect::All,
                TextureUse::ResolveDestination,
            ),
        ],
    );
}

#[test]
fn absent_depth_ops_leave_depth_read_only_while_stencil_is_writable() {
    let mut catalog = FakeCatalog::new();
    let range = TextureSubresourceRange {
        base_mip_level: 0,
        mip_level_count: 1,
        base_array_layer: 3,
        array_layer_count: 2,
    };
    let (texture, view) = add_view(
        &mut catalog,
        TextureFormat::Depth24PlusStencil8,
        TextureAspect::All,
        range,
        1,
    );
    let descriptor = render_pass_descriptor(
        Vec::new(),
        Some(DepthStencilAttachment {
            view,
            depth_ops: None,
            stencil_ops: Some(AttachmentOps {
                load: LoadOp::Load,
                store: StoreOp::Store,
            }),
        }),
    );

    let plan = collect_access_plan(&submission(vec![render(descriptor, Vec::new())]), &catalog)
        .expect("depth/stencil attachment accesses resolve");

    assert!(plan.buffers.is_empty());
    assert_eq!(
        plan.textures,
        vec![
            access(
                CommandSite::PassBegin,
                texture,
                range,
                TextureAspect::DepthOnly,
                TextureUse::DepthStencilAttachmentReadOnly,
            ),
            access(
                CommandSite::PassBegin,
                texture,
                range,
                TextureAspect::StencilOnly,
                TextureUse::DepthStencilAttachmentWrite,
            ),
            access(
                CommandSite::PassEnd,
                texture,
                range,
                TextureAspect::DepthOnly,
                TextureUse::DepthStencilAttachmentReadOnly,
            ),
            access(
                CommandSite::PassEnd,
                texture,
                range,
                TextureAspect::StencilOnly,
                TextureUse::DepthStencilAttachmentWrite,
            ),
        ],
    );
}

fn add_view(
    catalog: &mut FakeCatalog,
    format: TextureFormat,
    aspect: TextureAspect,
    range: TextureSubresourceRange,
    sample_count: u32,
) -> (TextureHandle, TextureViewHandle) {
    let texture = catalog.add_texture(crate::TextureDescriptor {
        sample_count,
        ..texture_descriptor(
            format,
            crate::TextureDimension::D2,
            Extent3d {
                width: 64,
                height: 32,
                depth_or_array_layers: 8,
            },
        )
    });
    let view = catalog.add_texture_view(texture_view(
        texture,
        format,
        TextureViewDimension::D2Array,
        aspect,
        range,
    ));
    (texture, view)
}

fn access(
    site: CommandSite,
    texture: TextureHandle,
    range: TextureSubresourceRange,
    aspect: TextureAspect,
    usage: TextureUse,
) -> TextureAccess {
    TextureAccess {
        position: CommandPosition { operation: 0, site },
        texture,
        range,
        aspect,
        usage,
    }
}
