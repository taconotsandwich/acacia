use super::artifact::{ManagedProducerFileArtifact, ManagedWorkerArtifact, ManagedWorkerResult};

/// The fixture engine assembly advertises the managed ABI and editor capability.
const REVIEWED_MANAGED_ABI: i32 =
    acacia_script_cs::hosting::abi::MANAGED_ABI_VERSION | acacia_script_cs::hosting::abi::MANAGED_ABI_EDITOR_CAPABILITY;
const ENGINE_ASSEMBLY_ROLE: &str = "engine-assembly";
const ENGINE_ASSEMBLY_PATH: &str = "managed-artifacts/bin/ManagedRuntimeFixture/release/Acacia.Engine.dll";

#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::scenario) struct ManagedAbiObservation {
    pub(in crate::scenario) abi_version: i32,
    pub(in crate::scenario) managed_play_loaded: bool,
    pub(in crate::scenario) script_dispatch_ready: bool,
    pub(in crate::scenario) data_dispatch_ready: bool,
    pub(in crate::scenario) play_dispatch_ready: bool,
    expected_engine_assembly: ManagedProducerFileArtifact,
    pub(in crate::scenario) resolved_engine_assembly: ManagedProducerFileArtifact,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::scenario) enum ManagedAbiViolation {
    WrongWorkerResult,
    AmbiguousEngineProvenance,
    WrongMarker,
    NotReady,
    WrongAssemblyProvenance,
}

pub(in crate::scenario) fn observe_managed_abi(
    artifact: &ManagedWorkerArtifact,
) -> Result<ManagedAbiObservation, ManagedAbiViolation> {
    let mut engine_files = artifact
        .producer
        .files
        .iter()
        .filter(|file| file.role == ENGINE_ASSEMBLY_ROLE);
    let expected_engine_assembly = engine_files
        .next()
        .cloned()
        .ok_or(ManagedAbiViolation::AmbiguousEngineProvenance)?;
    if engine_files.next().is_some() {
        return Err(ManagedAbiViolation::AmbiguousEngineProvenance);
    }
    let ManagedWorkerResult::AbiReadiness {
        abi_version,
        managed_play_loaded,
        script_dispatch_ready,
        data_dispatch_ready,
        play_dispatch_ready,
        engine_assembly,
    } = &artifact.result
    else {
        return Err(ManagedAbiViolation::WrongWorkerResult);
    };
    Ok(ManagedAbiObservation {
        abi_version: *abi_version,
        managed_play_loaded: *managed_play_loaded,
        script_dispatch_ready: *script_dispatch_ready,
        data_dispatch_ready: *data_dispatch_ready,
        play_dispatch_ready: *play_dispatch_ready,
        expected_engine_assembly,
        resolved_engine_assembly: engine_assembly.clone(),
    })
}

pub(in crate::scenario) fn qualify_managed_abi(observation: &ManagedAbiObservation) -> Result<(), ManagedAbiViolation> {
    if observation.abi_version != REVIEWED_MANAGED_ABI {
        return Err(ManagedAbiViolation::WrongMarker);
    }
    if !observation.managed_play_loaded
        || !observation.script_dispatch_ready
        || !observation.data_dispatch_ready
        || !observation.play_dispatch_ready
    {
        return Err(ManagedAbiViolation::NotReady);
    }
    if observation.expected_engine_assembly.role != ENGINE_ASSEMBLY_ROLE
        || observation.expected_engine_assembly.path != ENGINE_ASSEMBLY_PATH
        || observation.resolved_engine_assembly != observation.expected_engine_assembly
    {
        return Err(ManagedAbiViolation::WrongAssemblyProvenance);
    }
    Ok(())
}

pub(in crate::scenario) fn reviewed_control_baseline(
    artifact: &ManagedWorkerArtifact,
) -> Result<ManagedAbiObservation, ManagedAbiViolation> {
    let mut baseline = observe_managed_abi(artifact)?;
    baseline.abi_version = REVIEWED_MANAGED_ABI;
    baseline.managed_play_loaded = true;
    baseline.script_dispatch_ready = true;
    baseline.data_dispatch_ready = true;
    baseline.play_dispatch_ready = true;
    baseline.resolved_engine_assembly = baseline.expected_engine_assembly.clone();
    Ok(baseline)
}

pub(in crate::scenario) fn verify_marker(observation: &ManagedAbiObservation) -> Result<(), String> {
    if observation.abi_version == REVIEWED_MANAGED_ABI {
        Ok(())
    } else {
        Err(format!(
            "managed ABI marker {:#x} is not reviewed {REVIEWED_MANAGED_ABI:#x}",
            observation.abi_version
        ))
    }
}

pub(in crate::scenario) fn verify_readiness(observation: &ManagedAbiObservation) -> Result<(), String> {
    if observation.managed_play_loaded
        && observation.script_dispatch_ready
        && observation.data_dispatch_ready
        && observation.play_dispatch_ready
    {
        Ok(())
    } else {
        Err(format!("managed session not ready: {}", readiness_text(observation)))
    }
}

pub(in crate::scenario) fn verify_provenance(observation: &ManagedAbiObservation) -> Result<(), String> {
    if observation.expected_engine_assembly.role == ENGINE_ASSEMBLY_ROLE
        && observation.expected_engine_assembly.path == ENGINE_ASSEMBLY_PATH
        && observation.resolved_engine_assembly == observation.expected_engine_assembly
    {
        Ok(())
    } else {
        Err(format!(
            "managed assembly provenance mismatch: expected={:?}; resolved={:?}",
            observation.expected_engine_assembly, observation.resolved_engine_assembly
        ))
    }
}

fn readiness_text(observation: &ManagedAbiObservation) -> String {
    format!(
        "managed-play-loaded={}; script-dispatch-ready={}; data-dispatch-ready={}; \
         play-dispatch-ready={}",
        observation.managed_play_loaded,
        observation.script_dispatch_ready,
        observation.data_dispatch_ready,
        observation.play_dispatch_ready
    )
}
