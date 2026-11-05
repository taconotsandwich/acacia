use std::{collections::BTreeSet, ffi::OsString};

use super::{
    ANDROID_TOOLCHAIN_PROBE_ID, BARE_TOOLCHAIN_PROBE_ID, CapabilityProbeRegistry, ExecutionTarget,
    HostCapabilityProbeCollectionError, RunnerCapability, WEB_TOOLCHAIN_PROBE_ID,
};
use crate::contract::{
    ScenarioCapability,
    execution::{
        COMPLETE_DESCENDANT_CONTAINMENT_CAPABILITY_ENV, CapabilityPreflightOutcome,
        CapabilityPreflightReason, preflight::preflight_runner_capability_values,
    },
};

const CONTAINMENT_REQUIREMENT: RunnerCapability = RunnerCapability {
    capability: ScenarioCapability::CompleteDescendantContainment,
    environment_variable: COMPLETE_DESCENDANT_CONTAINMENT_CAPABILITY_ENV,
    required_value: "1",
};

enum SubprocessProbeGate {
    Available,
    Blocked { reason: String },
}

pub(super) fn collect_host_capability_probes_with(
    requirements: &[RunnerCapability],
    execution_target: ExecutionTarget,
    mut probe: impl FnMut(
        ScenarioCapability,
        ExecutionTarget,
        &mut CapabilityProbeRegistry,
    ) -> Result<(), String>,
) -> Result<CapabilityProbeRegistry, HostCapabilityProbeCollectionError> {
    let mut requested = requirements
        .iter()
        .map(|requirement| requirement.capability)
        .collect::<BTreeSet<_>>();
    let unsupported = requested
        .iter()
        .copied()
        .filter(|capability| !is_supported_host_capability(*capability))
        .collect::<Vec<_>>();
    if !unsupported.is_empty() {
        return Err(
            HostCapabilityProbeCollectionError::UnsupportedCapabilities {
                capabilities: unsupported,
            },
        );
    }

    let mut registry = CapabilityProbeRegistry::default();
    let subprocess_gate = if requested.remove(&ScenarioCapability::CompleteDescendantContainment) {
        dispatch_probe(
            ScenarioCapability::CompleteDescendantContainment,
            execution_target,
            &mut registry,
            &mut probe,
        )?;
        Some(qualify_subprocess_probe_gate(&registry).map_err(|reason| {
            HostCapabilityProbeCollectionError::ProbeRegistration {
                capability: ScenarioCapability::CompleteDescendantContainment,
                reason,
            }
        })?)
    } else {
        None
    };

    for capability in requested {
        if let (Some(SubprocessProbeGate::Blocked { reason }), Some(probe_id)) =
            (&subprocess_gate, subprocess_probe_id(capability))
        {
            registry
                .register_unavailable(
                    capability,
                    probe_id,
                    format!(
                        "{} probe was not dispatched because {reason}",
                        capability.as_str()
                    ),
                )
                .map_err(
                    |reason| HostCapabilityProbeCollectionError::ProbeRegistration {
                        capability,
                        reason,
                    },
                )?;
            continue;
        }
        dispatch_probe(capability, execution_target, &mut registry, &mut probe)?;
    }
    Ok(registry)
}

fn dispatch_probe(
    capability: ScenarioCapability,
    execution_target: ExecutionTarget,
    registry: &mut CapabilityProbeRegistry,
    probe: &mut impl FnMut(
        ScenarioCapability,
        ExecutionTarget,
        &mut CapabilityProbeRegistry,
    ) -> Result<(), String>,
) -> Result<(), HostCapabilityProbeCollectionError> {
    probe(capability, execution_target, registry).map_err(|reason| {
        HostCapabilityProbeCollectionError::ProbeRegistration { capability, reason }
    })
}

fn qualify_subprocess_probe_gate(
    registry: &CapabilityProbeRegistry,
) -> Result<SubprocessProbeGate, String> {
    let summary = preflight_runner_capability_values(&[CONTAINMENT_REQUIREMENT], registry, |_| {
        Some(OsString::from(CONTAINMENT_REQUIREMENT.required_value))
    });
    match &summary.outcomes()[0] {
        CapabilityPreflightOutcome::Available { probe, .. } => probe
            .validate_complete_descendant_containment()
            .map(|()| SubprocessProbeGate::Available)
            .map_err(|reason| format!("containment lease qualification failed: {reason}")),
        CapabilityPreflightOutcome::Unavailable { reason, .. } => {
            Ok(SubprocessProbeGate::Blocked {
                reason: unavailable_containment_reason(reason)?,
            })
        }
        CapabilityPreflightOutcome::Failed { reason, .. } => Ok(SubprocessProbeGate::Blocked {
            reason: failed_containment_reason(reason)?,
        }),
    }
}

fn unavailable_containment_reason(reason: &CapabilityPreflightReason) -> Result<String, String> {
    match reason {
        CapabilityPreflightReason::ProbeUnavailable { probe_id, reason } => Ok(format!(
            "containment probe `{probe_id}` was unavailable: {reason}"
        )),
        CapabilityPreflightReason::InsufficientGuarantee { probe_id, facts } => Ok(format!(
            "containment probe `{probe_id}` retained an insufficient guarantee: expected {:?}, \
             observed {:?}, backend `{}`",
            facts.expected(),
            facts.observed(),
            facts.backend().as_str()
        )),
        other => Err(format!(
            "containment qualification produced an impossible unavailable reason: {other:?}"
        )),
    }
}

fn failed_containment_reason(reason: &CapabilityPreflightReason) -> Result<String, String> {
    match reason {
        CapabilityPreflightReason::ProbeFailed { probe_id, reason } => {
            Ok(format!("containment probe `{probe_id}` failed: {reason}"))
        }
        CapabilityPreflightReason::ProbeResultMissing => {
            Err("containment probe returned without registering a typed result".to_owned())
        }
        other => Err(format!(
            "containment qualification produced an impossible failed reason: {other:?}"
        )),
    }
}

const fn subprocess_probe_id(capability: ScenarioCapability) -> Option<&'static str> {
    match capability {
        ScenarioCapability::AndroidToolchain => Some(ANDROID_TOOLCHAIN_PROBE_ID),
        ScenarioCapability::WebToolchain => Some(WEB_TOOLCHAIN_PROBE_ID),
        ScenarioCapability::BareToolchain => Some(BARE_TOOLCHAIN_PROBE_ID),
        ScenarioCapability::Gpu
        | ScenarioCapability::UnixEditorHost
        | ScenarioCapability::CompleteDescendantContainment
        | ScenarioCapability::NativeFfi
        | ScenarioCapability::Dotnet
        | ScenarioCapability::Nativeaot
        | ScenarioCapability::TargetDevice => None,
    }
}

pub(super) const fn is_supported_host_capability(capability: ScenarioCapability) -> bool {
    matches!(
        capability,
        ScenarioCapability::Gpu
            | ScenarioCapability::UnixEditorHost
            | ScenarioCapability::CompleteDescendantContainment
            | ScenarioCapability::NativeFfi
            | ScenarioCapability::Dotnet
            | ScenarioCapability::AndroidToolchain
            | ScenarioCapability::WebToolchain
            | ScenarioCapability::BareToolchain
            | ScenarioCapability::TargetDevice
    )
}
