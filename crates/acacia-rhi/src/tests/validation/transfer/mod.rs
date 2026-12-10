use crate::{
    AstcBlock, AstcChannel, BufferDataLayout, BufferTextureCopyView, BufferUsages, CommandPacket, Extent3d,
    FrameOperation, GraphicsCapabilities, GraphicsFeatures, GraphicsLimits, Origin3d, QueryType, RhiError,
    TextureAspect, TextureCopyView, TextureDescriptor, TextureFormat, TransferCommand, TransferPacket,
};

use super::test_support::{TestResolver, copyable_texture};

fn capabilities() -> GraphicsCapabilities {
    GraphicsCapabilities {
        features: GraphicsFeatures::empty(),
        limits: GraphicsLimits::default(),
        formats: Vec::new(),
        timestamp_period_picoseconds: crate::Fact::unavailable(),
    }
}

fn transfer(commands: Vec<TransferCommand>) -> CommandPacket {
    CommandPacket {
        label: None,
        operations: vec![FrameOperation::Transfer(TransferPacket { label: None, commands })],
    }
}

fn reject(resolver: &TestResolver, commands: Vec<TransferCommand>) -> String {
    transfer(commands)
        .validate(&capabilities(), resolver)
        .unwrap_err()
        .to_string()
}

#[test]
fn buffer_uploads_require_portable_copy_alignment() {
    let mut resolver = TestResolver::new();
    let buffer = resolver.add_buffer(256, BufferUsages::COPY_DST);

    let error = reject(
        &resolver,
        vec![TransferCommand::WriteBuffer {
            buffer,
            offset: 2,
            data: vec![0; 4].into(),
        }],
    );
    assert!(error.contains("buffer write offset"));
}

#[test]
fn buffer_writes_reject_ranges_past_the_resolved_size() {
    let mut resolver = TestResolver::new();
    let buffer = resolver.add_buffer(16, BufferUsages::COPY_DST);

    let error = reject(
        &resolver,
        vec![TransferCommand::WriteBuffer {
            buffer,
            offset: 8,
            data: vec![0; 12].into(),
        }],
    );
    assert!(error.contains("buffer write range"));

    assert!(
        transfer(vec![TransferCommand::WriteBuffer {
            buffer,
            offset: 4,
            data: vec![0; 12].into(),
        }])
        .validate(&capabilities(), &resolver)
        .is_ok()
    );
}

#[test]
fn transfers_reject_a_buffer_missing_its_copy_usage() {
    let mut resolver = TestResolver::new();
    let buffer = resolver.add_buffer(64, BufferUsages::STORAGE);

    let error = reject(
        &resolver,
        vec![TransferCommand::WriteBuffer {
            buffer,
            offset: 0,
            data: vec![0; 4].into(),
        }],
    );
    assert!(error.contains("lacks its required usage"));
}

#[test]
fn transfers_reject_a_buffer_with_an_active_readback() {
    let mut resolver = TestResolver::new();
    let buffer = resolver.add_mapped_buffer(64, BufferUsages::COPY_DST);

    let error = reject(
        &resolver,
        vec![TransferCommand::WriteBuffer {
            buffer,
            offset: 0,
            data: vec![0; 4].into(),
        }],
    );
    assert!(error.contains("active readback"));
}

#[test]
fn buffer_self_copies_reject_overlapping_ranges() {
    let mut resolver = TestResolver::new();
    let buffer = resolver.add_buffer(256, BufferUsages::COPY_SRC | BufferUsages::COPY_DST);

    let overlapping = |source_offset, destination_offset| TransferCommand::CopyBufferToBuffer {
        source: buffer,
        source_offset,
        destination: buffer,
        destination_offset,
        size: 16,
    };

    let error = reject(&resolver, vec![overlapping(0, 8)]);
    assert!(error.contains("overlap"));

    assert!(
        transfer(vec![overlapping(0, 16)])
            .validate(&capabilities(), &resolver)
            .is_ok()
    );
}

#[test]
fn query_resolve_offsets_require_256_byte_alignment() {
    let mut resolver = TestResolver::new();
    let query_set = resolver.add_query_set(QueryType::Occlusion, 4);
    let destination = resolver.add_buffer(1_024, BufferUsages::QUERY_RESOLVE);

    let resolve = |destination_offset| TransferCommand::ResolveQuerySet {
        query_set,
        first_query: 0,
        query_count: 2,
        destination,
        destination_offset,
    };

    let error = reject(&resolver, vec![resolve(8)]);
    assert!(error.contains("query resolve offset"));

    assert!(
        transfer(vec![resolve(256)])
            .validate(&capabilities(), &resolver)
            .is_ok()
    );
}

#[test]
fn query_resolves_reject_a_range_past_the_set() {
    let mut resolver = TestResolver::new();
    let query_set = resolver.add_query_set(QueryType::Occlusion, 4);
    let destination = resolver.add_buffer(1_024, BufferUsages::QUERY_RESOLVE);

    let error = reject(
        &resolver,
        vec![TransferCommand::ResolveQuerySet {
            query_set,
            first_query: 3,
            query_count: 2,
            destination,
            destination_offset: 0,
        }],
    );
    assert!(error.contains("query range is out of bounds"));
}

#[test]
fn timestamp_writes_require_timestamp_query_feature() {
    let mut resolver = TestResolver::new();
    let query_set = resolver.add_query_set(QueryType::Timestamp, 1);
    let error = transfer(vec![TransferCommand::WriteTimestamp {
        query_set,
        query_index: 0,
    }])
    .validate(&capabilities(), &resolver)
    .unwrap_err();

    let RhiError::InvalidCommand { reason, .. } = &error else {
        panic!("unexpected error: {error}");
    };
    assert!(reason.contains("TIMESTAMP_QUERY"));
    assert!(!reason.contains("TIMESTAMP_QUERY_INSIDE_ENCODERS"));

    let mut supported = capabilities();
    supported.features = GraphicsFeatures::TIMESTAMP_QUERY | GraphicsFeatures::TIMESTAMP_QUERY_INSIDE_ENCODERS;
    assert!(
        transfer(vec![TransferCommand::WriteTimestamp {
            query_set,
            query_index: 0,
        }])
        .validate(&supported, &resolver)
        .is_ok()
    );
}

#[test]
fn texture_uploads_reject_a_region_past_the_mip() {
    let mut resolver = TestResolver::new();
    let texture = resolver.add_texture(copyable_texture(8, 8, 1));

    let error = reject(
        &resolver,
        vec![TransferCommand::WriteTexture {
            destination: TextureCopyView {
                texture,
                mip_level: 0,
                origin: Origin3d { x: 4, y: 0, z: 0 },
                aspect: TextureAspect::All,
            },
            layout: BufferDataLayout {
                offset: 0,
                bytes_per_row: Some(32),
                rows_per_image: None,
            },
            size: Extent3d {
                width: 8,
                height: 8,
                depth_or_array_layers: 1,
            },
            data: vec![0; 256].into(),
        }],
    );
    assert!(error.contains("out of bounds"));
}

#[test]
fn buffer_texture_copies_require_256_byte_rows() {
    let mut resolver = TestResolver::new();
    let texture = resolver.add_texture(copyable_texture(8, 8, 1));
    let buffer = resolver.add_buffer(4_096, BufferUsages::COPY_SRC);

    let copy = |bytes_per_row| TransferCommand::CopyBufferToTexture {
        source: BufferTextureCopyView {
            buffer,
            layout: BufferDataLayout {
                offset: 0,
                bytes_per_row: Some(bytes_per_row),
                rows_per_image: None,
            },
        },
        destination: TextureCopyView {
            texture,
            mip_level: 0,
            origin: Origin3d { x: 0, y: 0, z: 0 },
            aspect: TextureAspect::All,
        },
        size: Extent3d {
            width: 8,
            height: 8,
            depth_or_array_layers: 1,
        },
    };

    let error = reject(&resolver, vec![copy(32)]);
    assert!(error.contains("256-byte row alignment"));

    assert!(transfer(vec![copy(256)]).validate(&capabilities(), &resolver).is_ok());
}

#[test]
fn multi_row_copies_require_an_explicit_row_stride() {
    // Metal derived a tight stride when the caller omitted one; wgpu has always
    // demanded the caller state it once the copy spans rows.
    let mut resolver = TestResolver::new();
    let texture = resolver.add_texture(copyable_texture(2, 2, 1));
    let size = Extent3d {
        width: 2,
        height: 2,
        depth_or_array_layers: 1,
    };
    let write = |layout| TransferCommand::WriteTexture {
        destination: TextureCopyView {
            texture,
            mip_level: 0,
            origin: Origin3d::default(),
            aspect: TextureAspect::All,
        },
        layout,
        size,
        data: vec![0; 16].into(),
    };

    let error = reject(
        &resolver,
        vec![write(BufferDataLayout {
            offset: 0,
            bytes_per_row: None,
            rows_per_image: None,
        })],
    );
    assert!(error.contains("multi-row texel copies require bytes_per_row"));

    assert!(
        transfer(vec![write(BufferDataLayout {
            offset: 0,
            bytes_per_row: Some(8),
            rows_per_image: Some(2),
        })])
        .validate(&capabilities(), &resolver)
        .is_ok()
    );
}

#[test]
fn multi_image_copies_require_an_explicit_image_stride() {
    let mut resolver = TestResolver::new();
    let texture = resolver.add_texture(copyable_texture(2, 1, 2));
    let write = |rows_per_image| TransferCommand::WriteTexture {
        destination: TextureCopyView {
            texture,
            mip_level: 0,
            origin: Origin3d::default(),
            aspect: TextureAspect::All,
        },
        layout: BufferDataLayout {
            offset: 0,
            bytes_per_row: Some(8),
            rows_per_image,
        },
        size: Extent3d {
            width: 2,
            height: 1,
            depth_or_array_layers: 2,
        },
        data: vec![0; 16].into(),
    };

    let error = reject(&resolver, vec![write(None)]);
    assert!(
        error.contains("multi-image texel copies require rows_per_image"),
        "{error}"
    );

    transfer(vec![write(Some(1))])
        .validate(&capabilities(), &resolver)
        .expect("an explicit image stride lets the copy span layers");
}

#[test]
fn compressed_upload_extent_must_describe_complete_blocks() {
    let mut resolver = TestResolver::new();
    let texture = resolver.add_texture(TextureDescriptor {
        format: TextureFormat::Astc {
            block: AstcBlock::B4x4,
            channel: AstcChannel::UnormSrgb,
        },
        ..copyable_texture(2, 2, 1)
    });

    let error = reject(
        &resolver,
        vec![TransferCommand::WriteTexture {
            destination: TextureCopyView {
                texture,
                mip_level: 0,
                origin: Origin3d::default(),
                aspect: TextureAspect::All,
            },
            layout: BufferDataLayout {
                offset: 0,
                bytes_per_row: Some(16),
                rows_per_image: None,
            },
            size: Extent3d {
                width: 2,
                height: 2,
                depth_or_array_layers: 1,
            },
            data: vec![0; 16].into(),
        }],
    );
    assert!(error.contains("block aligned"));
}

#[test]
fn depth_buffer_copies_must_cover_the_whole_mip() {
    let mut resolver = TestResolver::new();
    let texture = resolver.add_texture(TextureDescriptor {
        format: TextureFormat::Depth32Float,
        ..copyable_texture(4, 1, 1)
    });
    let buffer = resolver.add_buffer(4_096, BufferUsages::COPY_DST);

    let error = reject(
        &resolver,
        vec![TransferCommand::CopyTextureToBuffer {
            source: TextureCopyView {
                texture,
                mip_level: 0,
                origin: Origin3d::default(),
                aspect: TextureAspect::All,
            },
            destination: BufferTextureCopyView {
                buffer,
                layout: BufferDataLayout {
                    offset: 0,
                    bytes_per_row: Some(256),
                    rows_per_image: None,
                },
            },
            size: Extent3d {
                width: 2,
                height: 1,
                depth_or_array_layers: 1,
            },
        }],
    );
    assert!(error.contains("full mip width and height"));
}

#[test]
fn depth32float_may_be_read_into_a_buffer_but_not_written_from_one() {
    let mut resolver = TestResolver::new();
    let texture = resolver.add_texture(TextureDescriptor {
        format: TextureFormat::Depth32Float,
        ..copyable_texture(2, 1, 1)
    });
    let buffer = resolver.add_buffer(4_096, BufferUsages::COPY_SRC | BufferUsages::COPY_DST);
    let view = TextureCopyView {
        texture,
        mip_level: 0,
        origin: Origin3d::default(),
        aspect: TextureAspect::All,
    };
    let buffer_view = BufferTextureCopyView {
        buffer,
        layout: BufferDataLayout {
            offset: 0,
            bytes_per_row: Some(256),
            rows_per_image: None,
        },
    };
    let size = Extent3d {
        width: 2,
        height: 1,
        depth_or_array_layers: 1,
    };

    assert!(
        transfer(vec![TransferCommand::CopyTextureToBuffer {
            source: view,
            destination: buffer_view,
            size,
        }])
        .validate(&capabilities(), &resolver)
        .is_ok()
    );

    let error = reject(
        &resolver,
        vec![TransferCommand::CopyBufferToTexture {
            source: buffer_view,
            destination: view,
            size,
        }],
    );
    assert!(error.contains("forbidden for this buffer-texture copy direction"));
}

#[test]
fn buffer_copy_ranges_may_be_adjacent_but_not_overlap() {
    use crate::validation::buffer_copy_ranges_overlap;

    assert!(buffer_copy_ranges_overlap(0, 4, 8));
    assert!(!buffer_copy_ranges_overlap(0, 8, 8));
    assert!(!buffer_copy_ranges_overlap(8, 0, 8));
}

#[test]
fn a_two_plane_texture_copies_each_plane_at_its_own_extent() {
    let mut resolver = TestResolver::new();
    let texture = resolver.add_texture(TextureDescriptor {
        format: TextureFormat::Nv12,
        ..copyable_texture(8, 8, 1)
    });
    let write = |aspect, width, height| TransferCommand::WriteTexture {
        destination: TextureCopyView {
            texture,
            mip_level: 0,
            origin: Origin3d::default(),
            aspect,
        },
        layout: BufferDataLayout {
            offset: 0,
            bytes_per_row: Some(16),
            rows_per_image: None,
        },
        size: Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        data: vec![0; 128].into(),
    };

    // The luma plane is the texture's size and the chroma plane, two bytes a
    // texel, half of it each way.
    assert!(
        transfer(vec![
            write(TextureAspect::Plane0, 8, 8),
            write(TextureAspect::Plane1, 4, 4),
        ])
        .validate(&capabilities(), &resolver)
        .is_ok()
    );
    let error = reject(&resolver, vec![write(TextureAspect::Plane1, 8, 8)]);
    assert!(error.contains("out of bounds"));
    let error = reject(&resolver, vec![write(TextureAspect::All, 8, 8)]);
    assert!(error.contains("not copyable"));

    let copy = TextureCopyView {
        texture,
        mip_level: 0,
        origin: Origin3d::default(),
        aspect: TextureAspect::Plane0,
    };
    let other = resolver.add_texture(TextureDescriptor {
        format: TextureFormat::Nv12,
        ..copyable_texture(8, 8, 1)
    });
    let error = reject(
        &resolver,
        vec![TransferCommand::CopyTextureToTexture {
            source: copy,
            destination: TextureCopyView { texture: other, ..copy },
            size: Extent3d {
                width: 8,
                height: 8,
                depth_or_array_layers: 1,
            },
        }],
    );
    assert!(error.contains("one plane at a time"));
}

#[test]
fn a_texture_copy_is_bounded_by_its_mip_level_extent() {
    let mut resolver = TestResolver::new();
    let texture = resolver.add_texture(TextureDescriptor {
        mip_level_count: 2,
        ..copyable_texture(8, 8, 1)
    });
    let write = |width, height| TransferCommand::WriteTexture {
        destination: TextureCopyView {
            texture,
            mip_level: 1,
            origin: Origin3d::default(),
            aspect: TextureAspect::All,
        },
        layout: BufferDataLayout {
            offset: 0,
            bytes_per_row: Some(32),
            rows_per_image: None,
        },
        size: Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        data: vec![0; 256].into(),
    };

    // Mip 1 of an 8x8 texture is 4x4, so a full-width row or a full-height
    // column of mip 0 runs past it.
    assert!(transfer(vec![write(4, 4)]).validate(&capabilities(), &resolver).is_ok());
    assert!(reject(&resolver, vec![write(8, 1)]).contains("out of bounds"));
    assert!(reject(&resolver, vec![write(1, 8)]).contains("out of bounds"));
}

#[test]
fn d3_copy_regions_may_be_adjacent_but_not_overlap() {
    use crate::{TextureDimension, validation::texture_copy_regions_overlap};

    let size = Extent3d {
        width: 4,
        height: 4,
        depth_or_array_layers: 4,
    };
    let origin = Origin3d { x: 0, y: 0, z: 0 };
    let shifted_x = Origin3d { x: 3, y: 0, z: 0 };
    let clear_x = Origin3d { x: 4, y: 0, z: 0 };

    assert!(texture_copy_regions_overlap(
        TextureDimension::D3,
        origin,
        shifted_x,
        size
    ));
    assert!(!texture_copy_regions_overlap(
        TextureDimension::D3,
        origin,
        clear_x,
        size
    ));

    // A layered texture copies whole layers, so a different x origin does not
    // separate two regions the way it does inside a 3D box.
    assert!(texture_copy_regions_overlap(
        TextureDimension::D2,
        origin,
        clear_x,
        size
    ));
    assert!(!texture_copy_regions_overlap(
        TextureDimension::D2,
        origin,
        Origin3d { x: 0, y: 0, z: 4 },
        size
    ));
}
