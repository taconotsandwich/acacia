use super::*;
use acacia_rhi::BufferHandle;

#[test]
fn packed_buffer_upload_size_aligns_each_write_and_ignores_other_commands() {
    let commands = vec![
        TransferCommand::WriteBuffer {
            buffer: BufferHandle::PLACEHOLDER,
            offset: 0,
            data: vec![1; 5].into(),
        },
        TransferCommand::ClearBuffer {
            buffer: BufferHandle::PLACEHOLDER,
            offset: 0,
            size: Some(4),
        },
        TransferCommand::WriteBuffer {
            buffer: BufferHandle::PLACEHOLDER,
            offset: 8,
            data: vec![2; 4].into(),
        },
    ];

    assert_eq!(packed_buffer_upload_size(&commands).unwrap(), 12);
    assert_eq!(align_staging_offset(5).unwrap(), 8);
}
