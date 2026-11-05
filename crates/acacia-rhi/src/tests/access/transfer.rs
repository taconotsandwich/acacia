use crate::{
    BufferDataLayout, BufferTextureCopyView, BufferUsages, Extent3d, Origin3d, QueryType,
    TextureAspect, TextureCopyView, TextureDimension, TextureFormat, TextureHandle,
    TransferCommand,
    access::{
        BufferAccess, BufferRange, BufferUse, CommandPosition, CommandSite, TextureAccess,
        TextureSubresourceRange, TextureUse, collect_access_plan,
    },
};

use super::support::{FakeCatalog, submission, texture_descriptor, transfer};

fn position(operation: usize, command: usize) -> CommandPosition {
    CommandPosition {
        operation,
        site: CommandSite::Command(command),
    }
}

fn buffer_access(
    operation: usize,
    command: usize,
    buffer: crate::BufferHandle,
    offset: u64,
    size: Option<u64>,
    usage: BufferUse,
) -> BufferAccess {
    BufferAccess {
        position: position(operation, command),
        buffer,
        range: BufferRange { offset, size },
        usage,
    }
}

#[allow(clippy::too_many_arguments)]
fn texture_access(
    operation: usize,
    command: usize,
    texture: TextureHandle,
    base_array_layer: u32,
    array_layer_count: u32,
    aspect: TextureAspect,
    usage: TextureUse,
) -> TextureAccess {
    TextureAccess {
        position: position(operation, command),
        texture,
        range: TextureSubresourceRange {
            base_mip_level: 0,
            mip_level_count: 1,
            base_array_layer,
            array_layer_count,
        },
        aspect,
        usage,
    }
}

fn copy_view(texture: TextureHandle, layer: u32) -> TextureCopyView {
    TextureCopyView {
        texture,
        mip_level: 0,
        origin: Origin3d {
            x: 0,
            y: 0,
            z: layer,
        },
        aspect: TextureAspect::All,
    }
}

fn buffer_layout(offset: u64, bytes_per_row: u32, rows_per_image: u32) -> BufferDataLayout {
    BufferDataLayout {
        offset,
        bytes_per_row: Some(bytes_per_row),
        rows_per_image: Some(rows_per_image),
    }
}

fn d2_texture(catalog: &mut FakeCatalog) -> TextureHandle {
    catalog.add_texture(texture_descriptor(
        TextureFormat::Rgba8Unorm,
        TextureDimension::D2,
        Extent3d {
            width: 64,
            height: 32,
            depth_or_array_layers: 8,
        },
    ))
}

#[test]
fn every_transfer_command_reports_its_resource_roles_in_recorded_order() {
    let mut catalog = FakeCatalog::new();
    let buffer_usage =
        BufferUsages::COPY_SRC | BufferUsages::COPY_DST | BufferUsages::QUERY_RESOLVE;
    let written_buffer = catalog.add_buffer(1_024, buffer_usage);
    let copied_buffer_source = catalog.add_buffer(1_024, buffer_usage);
    let copied_buffer_destination = catalog.add_buffer(1_024, buffer_usage);
    let texture_upload_source = catalog.add_buffer(1_024, buffer_usage);
    let texture_download_destination = catalog.add_buffer(1_024, buffer_usage);
    let cleared_buffer = catalog.add_buffer(1_024, buffer_usage);
    let query_destination = catalog.add_buffer(1_024, buffer_usage);

    let written_texture = d2_texture(&mut catalog);
    let uploaded_texture = d2_texture(&mut catalog);
    let downloaded_texture = d2_texture(&mut catalog);
    let copied_texture_source = d2_texture(&mut catalog);
    let copied_texture_destination = d2_texture(&mut catalog);
    let query_set = catalog.add_query_set(QueryType::Timestamp, 16);

    let buffer_to_texture_size = Extent3d {
        width: 4,
        height: 3,
        depth_or_array_layers: 2,
    };
    let texture_to_buffer_size = Extent3d {
        width: 2,
        height: 2,
        depth_or_array_layers: 3,
    };
    let texture_to_texture_size = Extent3d {
        width: 8,
        height: 4,
        depth_or_array_layers: 2,
    };
    let commands = vec![
        TransferCommand::WriteBuffer {
            buffer: written_buffer,
            offset: 12,
            data: vec![1; 20].into(),
        },
        TransferCommand::WriteTexture {
            destination: copy_view(written_texture, 1),
            layout: buffer_layout(0, 32, 4),
            size: Extent3d {
                width: 4,
                height: 4,
                depth_or_array_layers: 3,
            },
            data: vec![0; 256].into(),
        },
        TransferCommand::CopyBufferToBuffer {
            source: copied_buffer_source,
            source_offset: 24,
            destination: copied_buffer_destination,
            destination_offset: 40,
            size: 64,
        },
        TransferCommand::CopyBufferToTexture {
            source: BufferTextureCopyView {
                buffer: texture_upload_source,
                layout: buffer_layout(32, 32, 4),
            },
            destination: copy_view(uploaded_texture, 2),
            size: buffer_to_texture_size,
        },
        TransferCommand::CopyTextureToBuffer {
            source: copy_view(downloaded_texture, 3),
            destination: BufferTextureCopyView {
                buffer: texture_download_destination,
                layout: buffer_layout(64, 16, 3),
            },
            size: texture_to_buffer_size,
        },
        TransferCommand::CopyTextureToTexture {
            source: copy_view(copied_texture_source, 4),
            destination: copy_view(copied_texture_destination, 0),
            size: texture_to_texture_size,
        },
        TransferCommand::ClearBuffer {
            buffer: cleared_buffer,
            offset: 128,
            size: None,
        },
        TransferCommand::ResolveQuerySet {
            query_set,
            first_query: 2,
            query_count: 3,
            destination: query_destination,
            destination_offset: 256,
        },
        TransferCommand::WriteTimestamp {
            query_set,
            query_index: 7,
        },
    ];
    let ordered = submission(vec![transfer(Vec::new()), transfer(commands)]);

    let plan = collect_access_plan(&ordered, &catalog).unwrap();

    assert_eq!(
        plan.buffers,
        vec![
            buffer_access(
                1,
                0,
                written_buffer,
                12,
                Some(20),
                BufferUse::TransferDestination,
            ),
            buffer_access(
                1,
                2,
                copied_buffer_source,
                24,
                Some(64),
                BufferUse::TransferSource,
            ),
            buffer_access(
                1,
                2,
                copied_buffer_destination,
                40,
                Some(64),
                BufferUse::TransferDestination,
            ),
            buffer_access(
                1,
                3,
                texture_upload_source,
                32,
                Some(208),
                BufferUse::TransferSource,
            ),
            buffer_access(
                1,
                4,
                texture_download_destination,
                64,
                Some(120),
                BufferUse::TransferDestination,
            ),
            buffer_access(
                1,
                6,
                cleared_buffer,
                128,
                None,
                BufferUse::TransferDestination,
            ),
            buffer_access(
                1,
                7,
                query_destination,
                256,
                Some(24),
                BufferUse::QueryResolveDestination,
            ),
        ]
    );
    assert_eq!(
        plan.textures,
        vec![
            texture_access(
                1,
                1,
                written_texture,
                1,
                3,
                TextureAspect::All,
                TextureUse::TransferDestination,
            ),
            texture_access(
                1,
                3,
                uploaded_texture,
                2,
                2,
                TextureAspect::All,
                TextureUse::TransferDestination,
            ),
            texture_access(
                1,
                4,
                downloaded_texture,
                3,
                3,
                TextureAspect::All,
                TextureUse::TransferSource,
            ),
            texture_access(
                1,
                5,
                copied_texture_source,
                4,
                2,
                TextureAspect::All,
                TextureUse::TransferSource,
            ),
            texture_access(
                1,
                5,
                copied_texture_destination,
                0,
                2,
                TextureAspect::All,
                TextureUse::TransferDestination,
            ),
        ]
    );
}

#[test]
fn three_dimensional_copies_widen_depth_slices_to_the_whole_mip() {
    let mut catalog = FakeCatalog::new();
    let descriptor = || {
        texture_descriptor(
            TextureFormat::Rgba8Unorm,
            TextureDimension::D3,
            Extent3d {
                width: 16,
                height: 16,
                depth_or_array_layers: 8,
            },
        )
    };
    let source = catalog.add_texture(descriptor());
    let destination = catalog.add_texture(descriptor());
    let ordered = submission(vec![transfer(vec![
        TransferCommand::CopyTextureToTexture {
            source: copy_view(source, 2),
            destination: copy_view(destination, 4),
            size: Extent3d {
                width: 4,
                height: 4,
                depth_or_array_layers: 3,
            },
        },
    ])]);

    let plan = collect_access_plan(&ordered, &catalog).unwrap();

    assert!(plan.buffers.is_empty());
    assert_eq!(
        plan.textures,
        vec![
            texture_access(
                0,
                0,
                source,
                0,
                1,
                TextureAspect::All,
                TextureUse::TransferSource,
            ),
            texture_access(
                0,
                0,
                destination,
                0,
                1,
                TextureAspect::All,
                TextureUse::TransferDestination,
            ),
        ]
    );
}
