use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

use acacia_script_rs::NodeRef;
use acacia_test::{TestCommand, TestDescriptor, TestFailure, TestProgress, TestStatus};
use serde::Deserialize;

use crate::Host;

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

pub fn discover(backend: &mut dyn Host) -> Result<Vec<TestDescriptor>, String> {
    let response = dispatch(backend, serde_json::json!({"op":"discover"}))?;
    parse_discovery(&response)
}

pub fn parse_discovery(response: &str) -> Result<Vec<TestDescriptor>, String> {
    let discovery: Discovery = serde_json::from_str(&response)
        .map_err(|error| format!("invalid managed test discovery: {error}"))?;
    let mut identities = BTreeSet::new();
    for descriptor in &discovery.tests {
        descriptor.validate()?;
        if descriptor.language != acacia_test::TestLanguage::Csharp {
            return Err("managed discovery returned a non-C# test".into());
        }
        if !identities.insert(&descriptor.id) {
            return Err(format!(
                "duplicate managed test identity: {}",
                descriptor.id
            ));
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
) -> Result<TestProgress, String> {
    let aliases: BTreeMap<_, _> = aliases
        .iter()
        .map(|(name, reference)| (name, reference.uuid().to_string()))
        .collect();
    let response = dispatch(
        backend,
        serde_json::json!({"op":"start", "id":id,
        "fixture_nodes":aliases, "artifact_root":artifact_root, "editor_callback":editor_callback}),
    )?;
    progress(&response, 0, 0)
}

pub fn poll(backend: &mut dyn Host, frame: u64, fixed_tick: u64) -> Result<TestProgress, String> {
    let response = dispatch(
        backend,
        serde_json::json!({"op":"poll", "frame":frame, "fixed_tick":fixed_tick}),
    )?;
    progress(&response, frame, fixed_tick)
}

pub fn cancel(backend: &mut dyn Host, frame: u64, fixed_tick: u64) -> Result<TestProgress, String> {
    let response = dispatch(
        backend,
        serde_json::json!({"op":"cancel", "frame":frame, "fixed_tick":fixed_tick}),
    )?;
    progress(&response, frame, fixed_tick)
}

fn progress(response: &str, frames: u64, fixed_ticks: u64) -> Result<TestProgress, String> {
    let progress: Progress = serde_json::from_str(response)
        .map_err(|error| format!("invalid managed test progress: {error}"))?;
    Ok(TestProgress {
        status: progress.status,
        frames,
        fixed_ticks,
        failures: progress.failures,
        commands: progress.commands,
        logs: Vec::new(),
    })
}

fn dispatch(backend: &mut dyn Host, request: serde_json::Value) -> Result<String, String> {
    backend.dispatch_managed(request)
}

#[cfg(test)]
#[path = "tests/managed.rs"]
mod tests;
