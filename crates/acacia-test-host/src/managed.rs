use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

use acacia_script_host::reference::NodeId;
use acacia_test::{
    TestCommand, TestDescriptor, TestDescriptorError, TestFailure, TestInstanceEvent, TestLanguage, TestProgress,
    TestStatus,
};
use serde::Deserialize;

use crate::{Host, HostError};

#[derive(Debug, thiserror::Error)]
pub enum ManagedTestError {
    #[error("{0}")]
    Host(#[from] HostError),
    #[error("invalid managed test discovery: {0}")]
    InvalidDiscovery(#[source] serde_json::Error),
    #[error("{0}")]
    InvalidDescriptor(#[from] TestDescriptorError),
    #[error("managed discovery returned a non-C# test")]
    NonCsharpTest { id: String, language: TestLanguage },
    #[error("duplicate managed test identity: {id}")]
    DuplicateIdentity { id: String },
    #[error("invalid managed test progress: {0}")]
    InvalidProgress(#[source] serde_json::Error),
}

#[derive(Deserialize)]
struct Discovery {
    tests: Vec<TestDescriptor>,
}

#[derive(Deserialize)]
struct Progress {
    status: TestStatus,
    #[serde(default)]
    failures: Vec<TestFailure>,
    #[serde(default)]
    commands: Vec<TestCommand>,
}

pub fn discover(backend: &mut dyn Host) -> Result<Vec<TestDescriptor>, ManagedTestError> {
    let response = dispatch(backend, serde_json::json!({"op":"discover"}))?;
    parse_discovery(&response)
}

pub fn parse_discovery(response: &str) -> Result<Vec<TestDescriptor>, ManagedTestError> {
    let discovery: Discovery = serde_json::from_str(response).map_err(ManagedTestError::InvalidDiscovery)?;
    let mut identities = BTreeSet::new();
    for descriptor in &discovery.tests {
        descriptor.validate()?;
        if descriptor.language != TestLanguage::Csharp {
            return Err(ManagedTestError::NonCsharpTest {
                id: descriptor.id.clone(),
                language: descriptor.language,
            });
        }
        if !identities.insert(&descriptor.id) {
            return Err(ManagedTestError::DuplicateIdentity {
                id: descriptor.id.clone(),
            });
        }
    }
    Ok(discovery.tests)
}

pub fn start(
    backend: &mut dyn Host,
    id: &str,
    aliases: &BTreeMap<String, NodeId>,
    artifact_root: &Path,
    editor_callback: Option<usize>,
) -> Result<TestProgress, ManagedTestError> {
    let aliases: BTreeMap<_, _> = aliases
        .iter()
        .map(|(name, reference)| (name, reference.value().to_string()))
        .collect();
    let response = dispatch(
        backend,
        serde_json::json!({"op":"start", "id":id,
        "fixture_nodes":aliases, "artifact_root":artifact_root, "editor_callback":editor_callback}),
    )?;
    progress(&response, 0, 0)
}

pub fn poll(backend: &mut dyn Host, frame: u64, fixed_tick: u64) -> Result<TestProgress, ManagedTestError> {
    let response = dispatch(
        backend,
        serde_json::json!({"op":"poll", "frame":frame, "fixed_tick":fixed_tick}),
    )?;
    progress(&response, frame, fixed_tick)
}

/// Give the running test what its runner told of the games beside it.
pub fn deliver_instances(
    backend: &mut dyn Host,
    events: &[TestInstanceEvent],
    frame: u64,
    fixed_tick: u64,
) -> Result<TestProgress, ManagedTestError> {
    let response = dispatch(
        backend,
        serde_json::json!({"op":"instances", "events":events, "frame":frame, "fixed_tick":fixed_tick}),
    )?;
    progress(&response, frame, fixed_tick)
}

pub fn cancel(backend: &mut dyn Host, frame: u64, fixed_tick: u64) -> Result<TestProgress, ManagedTestError> {
    let response = dispatch(
        backend,
        serde_json::json!({"op":"cancel", "frame":frame, "fixed_tick":fixed_tick}),
    )?;
    progress(&response, frame, fixed_tick)
}

fn progress(response: &str, frames: u64, fixed_ticks: u64) -> Result<TestProgress, ManagedTestError> {
    let progress: Progress = serde_json::from_str(response).map_err(ManagedTestError::InvalidProgress)?;
    Ok(TestProgress {
        status: progress.status,
        frames,
        fixed_ticks,
        failures: progress.failures,
        commands: progress.commands,
        logs: Vec::new(),
    })
}

fn dispatch(backend: &mut dyn Host, request: serde_json::Value) -> Result<String, HostError> {
    backend.dispatch_managed(request)
}

#[cfg(test)]
#[path = "tests/managed.rs"]
mod tests;
