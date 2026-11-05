use std::collections::BTreeSet;

use super::{
    WireAdapter, WireAutomationMode, WireCapability, WireCapabilityDecision, WireScenarioOutcome,
    WireTarget, validate_unique_by,
};
use crate::evidence::format::wire::capability::{WireCapabilityFacts, WireCapabilityResult};

pub(super) fn validate_declared_adapter_inventory(
    adapters: &[WireAdapter],
    automation: WireAutomationMode,
    outcome: WireScenarioOutcome,
) -> Result<(), String> {
    if automation == WireAutomationMode::Automated
        && outcome != WireScenarioOutcome::Disputed
        && adapters.is_empty()
    {
        return Err("non-disputed automated scenario has no declared adapter".to_owned());
    }
    Ok(())
}

pub(super) fn validate_platform_binding(
    wire_adapters: &[WireAdapter],
    wire_capabilities: &[WireCapability],
    target: &WireTarget,
) -> Result<(), String> {
    let target = target.to_domain();
    let adapters = wire_adapters
        .iter()
        .copied()
        .map(adapter_to_domain)
        .collect::<BTreeSet<_>>();
    let capabilities = wire_capabilities
        .iter()
        .map(|capability| capability.to_domain())
        .collect::<BTreeSet<_>>();
    let violations = crate::contract::platform_binding_violations(
        target.environment(),
        target.platform_target(),
        &adapters,
        &capabilities,
    );
    if violations.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "scenario adapter/capability target binding is invalid: {}",
            violations.join("; ")
        ))
    }
}

pub(super) fn validate_capabilities(
    values: &[WireCapabilityDecision],
    target: &WireTarget,
) -> Result<(), String> {
    for value in values {
        value.validate()?;
        if let WireCapabilityResult::Available {
            facts: WireCapabilityFacts::TargetDevice { target: actual, .. },
            ..
        } = &value.result
        {
            if Some(*actual) != target.platform_target {
                return Err(
                    "target-device capability facts differ from the scenario subject target"
                        .to_owned(),
                );
            }
        }
    }
    validate_unique_by(
        values,
        |left, right| left.capability < right.capability,
        "capability decisions",
    )
}

pub(super) const fn adapter_to_domain(adapter: WireAdapter) -> crate::ScenarioAdapter {
    match adapter {
        WireAdapter::RuntimePlay => crate::ScenarioAdapter::RuntimePlay,
        WireAdapter::NavigationQuery => crate::ScenarioAdapter::NavigationQuery,
        WireAdapter::PersistenceStore => crate::ScenarioAdapter::PersistenceStore,
        WireAdapter::InputFrame => crate::ScenarioAdapter::InputFrame,
        WireAdapter::SemanticUi => crate::ScenarioAdapter::SemanticUi,
        WireAdapter::AssetServer => crate::ScenarioAdapter::AssetServer,
        WireAdapter::EditorSession => crate::ScenarioAdapter::EditorSession,
        WireAdapter::EditorNdjsonProcess => crate::ScenarioAdapter::EditorNdjsonProcess,
        WireAdapter::EditorUi => crate::ScenarioAdapter::EditorUi,
        WireAdapter::ImportProcess => crate::ScenarioAdapter::ImportProcess,
        WireAdapter::CargoProcess => crate::ScenarioAdapter::CargoProcess,
        WireAdapter::CliProcess => crate::ScenarioAdapter::CliProcess,
        WireAdapter::Loopback => crate::ScenarioAdapter::Loopback,
        WireAdapter::ManagedCoreclr => crate::ScenarioAdapter::ManagedCoreclr,
        WireAdapter::ManagedNativeaot => crate::ScenarioAdapter::ManagedNativeaot,
        WireAdapter::GpuReadback => crate::ScenarioAdapter::GpuReadback,
        WireAdapter::PlatformBuild => crate::ScenarioAdapter::PlatformBuild,
    }
}
