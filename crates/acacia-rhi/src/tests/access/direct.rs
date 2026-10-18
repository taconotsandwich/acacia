use crate::{
    access::{
        take_direct_writes, AccessPlan, BufferAccess, BufferRange, BufferUse, CommandPosition,
        CommandSite,
    },
    BufferHandle, CommandPacket, ComputePassPacket, FrameOperation, OrderedSubmission,
    TransferCommand, TransferPacket,
};

fn handle(index: u32) -> BufferHandle {
    BufferHandle::from_parts(index, 1).unwrap()
}

fn at(operation: usize, command: usize) -> CommandPosition {
    CommandPosition {
        operation,
        site: CommandSite::Command(command),
    }
}

fn write(buffer: BufferHandle, offset: u64, data: Vec<u8>) -> TransferCommand<'static> {
    TransferCommand::WriteBuffer {
        buffer,
        offset,
        data: data.into(),
    }
}

fn transfer(commands: Vec<TransferCommand>) -> FrameOperation {
    FrameOperation::Transfer(TransferPacket {
        label: None,
        commands,
    })
}

fn packet(operations: Vec<FrameOperation>) -> CommandPacket {
    CommandPacket {
        label: None,
        operations,
    }
}

fn access(
    position: CommandPosition,
    buffer: BufferHandle,
    offset: u64,
    size: Option<u64>,
    usage: BufferUse,
) -> BufferAccess {
    BufferAccess {
        position,
        buffer,
        range: BufferRange { offset, size },
        usage,
    }
}

#[test]
fn positions_order_as_their_commands_run() {
    let at = |operation, site| CommandPosition { operation, site };
    let ordered = [
        at(0, CommandSite::PassBegin),
        at(0, CommandSite::Command(0)),
        at(0, CommandSite::Command(3)),
        at(0, CommandSite::PassEnd),
        at(1, CommandSite::PassBegin),
    ];
    assert!(ordered.windows(2).all(|pair| pair[0] < pair[1]));
}

#[test]
fn writes_go_direct_unless_an_earlier_command_touches_their_range() {
    let [written, other, bound, scratch] = [1, 2, 3, 4].map(handle);
    let submission = OrderedSubmission {
        label: None,
        packets: vec![
            packet(vec![transfer(vec![
                write(written, 0, vec![1; 16]),
                TransferCommand::CopyBufferToBuffer {
                    source: written,
                    source_offset: 0,
                    destination: scratch,
                    destination_offset: 0,
                    size: 16,
                },
                write(written, 0, vec![2; 16]),
                write(written, 32, vec![3; 16]),
                write(written, 32, vec![4; 16]),
                write(other, 0, vec![5; 16]),
                write(written, 64, Vec::new()),
            ])]),
            packet(vec![
                FrameOperation::Compute(ComputePassPacket {
                    label: None,
                    timestamp_writes: None,
                    commands: Vec::new(),
                }),
                transfer(vec![write(bound, 100, vec![6; 4])]),
            ]),
        ],
    };
    let destination = BufferUse::TransferDestination;
    let mut plan = AccessPlan {
        buffers: vec![
            access(at(0, 0), written, 0, Some(16), destination),
            access(at(0, 1), written, 0, Some(16), BufferUse::TransferSource),
            access(at(0, 1), scratch, 0, Some(16), destination),
            access(at(0, 2), written, 0, Some(16), destination),
            access(at(0, 3), written, 32, Some(16), destination),
            access(at(0, 4), written, 32, Some(16), destination),
            access(at(0, 5), other, 0, Some(16), destination),
            access(at(0, 6), written, 64, Some(0), destination),
            access(at(1, 2), bound, 0, None, BufferUse::StorageRead),
            access(at(2, 0), bound, 100, Some(4), destination),
        ],
        textures: Vec::new(),
    };
    let staged_plan: Vec<_> = plan
        .buffers
        .iter()
        .copied()
        .filter(|access| ![at(0, 0), at(0, 3), at(0, 4)].contains(&access.position))
        .collect();

    let direct = take_direct_writes(&submission, &mut plan, |buffer| buffer != other);

    // The first write has nothing before it, the second sits behind the copy
    // that reads its range, and the next two touch only bytes no GPU command
    // before them uses. An unwritable buffer, an empty write and a range a pass
    // binds whole all stay with the GPU.
    let chosen: Vec<_> = direct
        .iter()
        .map(|write| (write.position, write.buffer, write.offset, write.data))
        .collect();
    assert_eq!(
        chosen,
        [
            (at(0, 0), written, 0, &[1; 16][..]),
            (at(0, 3), written, 32, &[3; 16][..]),
            (at(0, 4), written, 32, &[4; 16][..]),
        ]
    );
    assert_eq!(plan.buffers, staged_plan);
}
