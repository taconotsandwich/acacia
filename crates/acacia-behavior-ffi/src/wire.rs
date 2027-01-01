use crate::ffi_types::FfiBehaviorState;
use crate::ffi_types::FfiBehaviorYield;
use acacia_behavior::engine::execution_bits;
use acacia_behavior::{BehaviorVm, VmYield};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;

const YIELD_LEAF: u8 = 0;
const YIELD_STATE_CHANGED: u8 = 1;
const YIELD_TASK_EXITED: u8 = 2;
const YIELD_COMPLETE: u8 = 3;
const YIELD_FEEDBACK: u8 = 4;

pub(super) fn encode_yield(vm: &BehaviorVm, yielded: VmYield) -> Result<FfiBehaviorYield, StatusCode> {
    let mut wire = FfiBehaviorYield {
        graph_revision: vm.graph_revision(),
        execution: 0,
        outcome_value: 0,
        leaf_index: 0,
        region_index: 0,
        from_state: -1,
        to_state: 0,
        priority: 0,
        outcome_kind: 0,
        delta_time: vm.evaluation_delta(),
        kind: 0,
        status: 0,
        leaf_kind: 0,
        just_entered: 0,
        forced: 0,
        cause: 0,
        exit_action: 0,
        reserved0: 0,
    };
    match yielded {
        VmYield::Leaf(request) => {
            wire.kind = YIELD_LEAF;
            wire.leaf_index = request.index;
            wire.leaf_kind = wire_leaf_kind(vm, request.index)?;
            if wire.leaf_kind != request.kind as u8 {
                return Err(wire_leaf_kind_error(request.index));
            }
            wire.just_entered = u8::from(request.just_entered);
            wire.execution = request.execution.map_or(0, execution_bits);
            wire.exit_action = u8::from(request.exit_action);
        }
        VmYield::StateChanged(change) => {
            wire.kind = YIELD_STATE_CHANGED;
            wire.region_index = wire_u32_index(change.region.value(), "region")?;
            wire.from_state = wire_optional_i32_index(change.from.map(|id| id.value()), "state")?;
            wire.to_state = wire_u32_index(change.to.value(), "state")?;
            wire.priority = change.priority;
            wire.forced = u8::from(change.forced);
            wire.execution = execution_bits(change.execution);
        }
        VmYield::TaskExited(exit) => {
            wire.kind = YIELD_TASK_EXITED;
            wire.leaf_index = exit.index;
            wire.leaf_kind = wire_leaf_kind(vm, exit.index)?;
            wire.execution = execution_bits(exit.execution);
            wire.status = exit.status as u8;
            wire.cause = exit.cause as u8;
        }
        VmYield::Feedback(feedback) => {
            wire.kind = YIELD_FEEDBACK;
            wire.execution = execution_bits(feedback.execution);
            wire.outcome_kind = feedback.outcome.kind;
            wire.outcome_value = feedback.outcome.value;
        }
        VmYield::Complete(status) => {
            wire.kind = YIELD_COMPLETE;
            wire.status = status as u8;
        }
    }
    Ok(wire)
}

pub(super) fn encode_state(vm: &BehaviorVm) -> Result<FfiBehaviorState, StatusCode> {
    Ok(FfiBehaviorState {
        graph_revision: vm.graph_revision(),
        current_state: wire_optional_i32_index(vm.current_state().map(|id| id.value()), "state")?,
        previous_state: wire_optional_i32_index(vm.previous_state().map(|id| id.value()), "state")?,
        tick_interval: vm.tick_interval(),
        tick_phase: vm.tick_phase(),
        rejected_ticks: vm.rejected_ticks(),
        dropped_feedback: vm.dropped_feedback(),
        status: vm.status() as u8,
        paused: u8::from(vm.is_paused()),
        phase: vm.phase() as u8,
        clock: vm.clock() as u8,
        pause_policy: vm.pause_policy() as u8,
        reserved0: 0,
        reserved1: 0,
        reserved2: 0,
    })
}

fn wire_u32_index(index: usize, label: &str) -> Result<u32, StatusCode> {
    u32::try_from(index).map_err(|_| wire_range_error(label))
}

fn wire_optional_i32_index(index: Option<usize>, label: &str) -> Result<i32, StatusCode> {
    index
        .map(|value| i32::try_from(value).map_err(|_| wire_range_error(label)))
        .transpose()
        .map(|value| value.unwrap_or(-1))
}

fn wire_range_error(label: &str) -> StatusCode {
    set_last_error(&format!("behavior {label} index exceeds the wire range"));
    StatusCode::InternalError
}

fn wire_leaf_kind(vm: &BehaviorVm, index: u32) -> Result<u8, StatusCode> {
    acacia_behavior::engine::behavior_graph_required_leaves(vm.graph())
        .get(index as usize)
        .map(|leaf| leaf.kind() as u8)
        .ok_or_else(|| wire_leaf_error(index))
}

fn wire_leaf_error(index: u32) -> StatusCode {
    set_last_error(&format!(
        "behavior leaf index {index} is not present in the compiled graph"
    ));
    StatusCode::InternalError
}

fn wire_leaf_kind_error(index: u32) -> StatusCode {
    set_last_error(&format!(
        "behavior leaf index {index} has a runtime kind that does not match the compiled graph"
    ));
    StatusCode::InternalError
}
