use std::path::Path;

use crate::{
    CapabilityExecutionDecision, CapabilityProbeLease, ClockControl, RandomnessControl,
    ScenarioCapability,
};

pub(super) fn validate_sealed_process_installation(
    adapter_name: &str,
    clock: ClockControl,
    randomness: RandomnessControl,
    filesystem_root: &Path,
    scenario_root: &Path,
    decision: &CapabilityExecutionDecision,
) -> Result<(), String> {
    validate_process_workspace_installation(
        adapter_name,
        clock,
        randomness,
        filesystem_root,
        scenario_root,
    )?;
    require_available_decision(adapter_name, decision)?;
    if decision.outcomes().is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{adapter_name} requires exactly zero capability leases, observed {:?}",
            decision
                .available_leases()
                .map(|lease| lease.capability().as_str())
                .collect::<Vec<_>>()
        ))
    }
}

pub(super) fn validate_cli_process_installation(
    adapter_name: &str,
    clock: ClockControl,
    randomness: RandomnessControl,
    filesystem_root: &Path,
    scenario_root: &Path,
    decision: &CapabilityExecutionDecision,
) -> Result<Vec<CapabilityProbeLease>, String> {
    validate_process_workspace_installation(
        adapter_name,
        clock,
        randomness,
        filesystem_root,
        scenario_root,
    )?;
    require_available_decision(adapter_name, decision)?;
    let mut retained = Vec::new();
    for lease in decision.available_leases() {
        match lease.capability() {
            ScenarioCapability::CompleteDescendantContainment => {
                lease.validate_complete_descendant_containment()?;
            }
            ScenarioCapability::NativeFfi => {
                lease.native_ffi_marker()?;
            }
            ScenarioCapability::BareToolchain => {
                lease.bare_toolchain()?;
            }
            capability => {
                return Err(format!(
                    "{adapter_name} does not accept the `{}` capability lease",
                    capability.as_str()
                ));
            }
        }
        retained.push(lease.clone());
    }
    Ok(retained)
}

fn validate_process_workspace_installation(
    adapter_name: &str,
    clock: ClockControl,
    randomness: RandomnessControl,
    filesystem_root: &Path,
    scenario_root: &Path,
) -> Result<(), String> {
    if !filesystem_root.is_dir() {
        return Err(format!(
            "{adapter_name} filesystem root {} is not an installed scenario directory",
            filesystem_root.display()
        ));
    }
    if !scenario_root.is_dir() || !filesystem_root.starts_with(scenario_root) {
        return Err(format!(
            "{adapter_name} scenario root {} does not own workspace root {}",
            scenario_root.display(),
            filesystem_root.display()
        ));
    }
    if clock != ClockControl::None {
        return Err(format!("{adapter_name} has no clock consumer or readback"));
    }
    if randomness != RandomnessControl::None {
        return Err(format!(
            "{adapter_name} has no random-seed consumer or readback"
        ));
    }
    Ok(())
}

fn require_available_decision(
    adapter_name: &str,
    decision: &CapabilityExecutionDecision,
) -> Result<(), String> {
    if !decision.qualifies_execution() {
        return Err(format!(
            "{adapter_name} requires an available capability decision, observed {:?}",
            decision.status()
        ));
    }
    Ok(())
}
