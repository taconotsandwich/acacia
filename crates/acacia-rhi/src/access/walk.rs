use crate::{CommandPacket, FrameOperation, OrderedSubmission, RhiResult};

use super::{
    AccessPlan, SubmissionCatalog, compute::collect_compute_accesses,
    render::collect_render_accesses, transfer::collect_transfer_accesses,
};

pub fn collect_access_plan(
    submission: &OrderedSubmission,
    catalog: &dyn SubmissionCatalog,
) -> RhiResult<AccessPlan> {
    let mut plan = AccessPlan::default();
    let mut operation_base = 0;
    for packet in &submission.packets {
        collect_packet_accesses(packet, operation_base, catalog, &mut plan)?;
        operation_base += packet.operations.len();
    }
    Ok(plan)
}

fn collect_packet_accesses(
    packet: &CommandPacket,
    operation_base: usize,
    catalog: &dyn SubmissionCatalog,
    plan: &mut AccessPlan,
) -> RhiResult<()> {
    for (packet_operation, operation) in packet.operations.iter().enumerate() {
        let operation_index = operation_base + packet_operation;
        match operation {
            FrameOperation::Transfer(packet) => {
                collect_transfer_accesses(operation_index, packet, catalog, plan)?;
            }
            FrameOperation::Compute(packet) => {
                collect_compute_accesses(operation_index, packet, catalog, plan)?;
            }
            FrameOperation::Render(packet) => {
                collect_render_accesses(operation_index, packet, catalog, plan)?;
            }
        }
    }
    Ok(())
}
