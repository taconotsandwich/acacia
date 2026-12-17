use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    path::Path,
};

use acacia_script_host::reference::NodeRef;
use acacia_test::{
    TestCommand, TestDescriptor, TestDescriptorError, TestFailure, TestLanguage, TestProgress, TestStatus,
};
use serde::Deserialize;

use crate::{Host, HostError};

#[derive(Debug)]
pub enum ManagedTestError {
    Host(HostError),
    InvalidDiscovery(serde_json::Error),
    InvalidDescriptor(TestDescriptorError),
    NonCsharpTest { id: String, language: TestLanguage },
    DuplicateIdentity { id: String },
    InvalidProgress(serde_json::Error),
}

impl fmt::Display for ManagedTestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Host(source) => fmt::Display::fmt(source, f),
            Self::InvalidDiscovery(source) => write!(f, "invalid managed test discovery: {source}"),
            Self::InvalidDescriptor(source) => fmt::Display::fmt(source, f),
            Self::NonCsharpTest { .. } => f.write_str("managed discovery returned a non-C# test"),
            Self::DuplicateIdentity { id } => write!(f, "duplicate managed test identity: {id}"),
            Self::InvalidProgress(source) => write!(f, "invalid managed test progress: {source}"),
        }
    }
}

impl std::error::Error for ManagedTestError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Host(source) => Some(source),
            Self::InvalidDiscovery(source) | Self::InvalidProgress(source) => Some(source),
            Self::InvalidDescriptor(source) => Some(source),
            Self::NonCsharpTest { .. } | Self::DuplicateIdentity { .. } => None,
        }
    }
}

impl From<HostError> for ManagedTestError {
    fn from(source: HostError) -> Self {
        Self::Host(source)
    }
}

impl From<TestDescriptorError> for ManagedTestError {
    fn from(source: TestDescriptorError) -> Self {
        Self::InvalidDescriptor(source)
    }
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
    aliases: &BTreeMap<String, NodeRef>,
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
