use crate::{
    BufferHandle, CommandPacket, FrameOperation, GraphicsCapabilities, GraphicsFeatures,
    GraphicsLimits, TransferCommand, TransferPacket,
};

#[test]
fn buffer_uploads_require_portable_copy_alignment() {
    let buffer = BufferHandle::from_parts(1, 1).unwrap();
    let frame = CommandPacket {
        label: None,
        operations: vec![FrameOperation::Transfer(TransferPacket {
            label: None,
            commands: vec![TransferCommand::WriteBuffer {
                buffer,
                offset: 2,
                data: vec![0; 4],
            }],
        })],
    };
    let capabilities = GraphicsCapabilities {
        features: GraphicsFeatures::empty(),
        limits: GraphicsLimits::default(),
        formats: Vec::new(),
        timestamp_period_picoseconds: crate::Fact::unavailable(),
    };

    let error = frame.validate(&capabilities).unwrap_err().to_string();
    assert!(error.contains("buffer write offset"));
}

#[test]
fn buffer_copy_ranges_may_be_adjacent_but_not_overlap() {
    use crate::validation::buffer_copy_ranges_overlap;

    assert!(buffer_copy_ranges_overlap(0, 4, 8));
    assert!(!buffer_copy_ranges_overlap(0, 8, 8));
    assert!(!buffer_copy_ranges_overlap(8, 0, 8));
}

#[test]
fn d3_copy_regions_may_be_adjacent_but_not_overlap() {
    use crate::{validation::texture_copy_regions_overlap, Extent3d, Origin3d, TextureDimension};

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
