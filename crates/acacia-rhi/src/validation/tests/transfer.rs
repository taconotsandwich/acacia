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
