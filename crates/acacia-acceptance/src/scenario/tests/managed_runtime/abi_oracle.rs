use crate::scenario::reviewed_managed::{
    ManagedProducerFileArtifact, ManagedWorkerArtifact, ManagedWorkerResult,
};

const REVIEWED_MANAGED_ABI: i32 = 1;
const ENGINE_ASSEMBLY_ROLE: &str = "engine-assembly";
const ENGINE_ASSEMBLY_PATH: &str =
    "managed-artifacts/bin/ManagedRuntimeFixture/release/Acacia.Engine.dll";

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct ManagedAbiObservation {
    pub(super) abi_version: i32,
    pub(super) managed_play_loaded: bool,
    pub(super) script_dispatch_ready: bool,
    pub(super) data_dispatch_ready: bool,
    pub(super) play_dispatch_ready: bool,
    expected_engine_assembly: ManagedProducerFileArtifact,
    pub(super) resolved_engine_assembly: ManagedProducerFileArtifact,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ManagedAbiViolation {
    WrongWorkerResult,
    AmbiguousEngineProvenance,
    WrongMarker,
    NotReady,
    WrongAssemblyProvenance,
}

pub(super) fn observe_managed_abi(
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

pub(super) fn qualify_managed_abi(
    observation: &ManagedAbiObservation,
) -> Result<(), ManagedAbiViolation> {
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
