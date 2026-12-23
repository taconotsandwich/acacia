//! What a run of a Play plan needs before it starts a process: the plan, the
//! executable of each instance, and the environment that starts it.

use std::{collections::BTreeMap, path::PathBuf};

use acacia_app::engine::LaunchKey;
use acacia_asset::RuntimeRole;
use acacia_project::{
    manifest::{ManifestError, ProjectManifest},
    play_plan::{InstanceTarget, InstanceView, LaunchReference, ReferenceSource, ResolvedInstance, ResolvedPlan},
};

use crate::error::RunError;

pub(super) mod supervisor;

/// The launch value that names the world a game starts in.
const WORLD_STARTUP: &str = "world.startup";

/// What each instance has published, by instance name and launch key.
type Published = BTreeMap<String, BTreeMap<String, String>>;

/// One instance of a plan with the executable of its role.
pub(super) struct InstanceLaunch<'a> {
    instance: &'a ResolvedInstance,
    executable: PathBuf,
}

/// The plan `name` of the project, once every instance of it can be started.
pub(super) fn resolve_plan(manifest: &ProjectManifest, name: &str) -> Result<ResolvedPlan, RunError> {
    let plan = manifest.plans.get(name).ok_or_else(|| RunError::UnknownPlan {
        plan: name.to_owned(),
        existing: manifest.plans.keys().cloned().collect(),
    })?;
    let plan = plan.resolve().map_err(|source| ManifestError::InvalidPlayPlan {
        plan: name.to_owned(),
        source: Box::new(source),
    })?;
    plan.instances().iter().try_for_each(check_instance)?;
    Ok(plan)
}

/// Refuse an instance that this run could not start once the plan is built.
fn check_instance(instance: &ResolvedInstance) -> Result<(), RunError> {
    let name = || instance.name().to_owned();
    if instance.target() == InstanceTarget::Web {
        return Err(RunError::PlanWebInstance { instance: name() });
    }
    if !instance.role().is_server() && instance.view() == InstanceView::Headless {
        return Err(RunError::PlanHeadlessClient { instance: name() });
    }
    let (missing, values) = missing_references(instance, &Published::new());
    if let Some(reference) = missing
        .into_iter()
        .find(|reference| reference.source == ReferenceSource::Session)
    {
        return Err(RunError::PlanSessionReference {
            instance: name(),
            key: reference.key,
        });
    }
    environment(instance, values).map(drop)
}

/// Every reference of `instance` that has no value in `published`, and the
/// launch values with an empty text in place of each.
fn missing_references(
    instance: &ResolvedInstance,
    published: &Published,
) -> (Vec<LaunchReference>, BTreeMap<String, String>) {
    let mut published = published.clone();
    let mut session = BTreeMap::new();
    let mut missing = Vec::new();
    loop {
        let reference = match instance.launch_values(&published, &session) {
            Ok(values) => return (missing, values),
            Err(reference) => reference,
        };
        let values = match &reference.source {
            ReferenceSource::Instance(name) => published.entry(name.clone()).or_default(),
            ReferenceSource::Session => &mut session,
        };
        values.insert(reference.key.clone(), String::new());
        missing.push(reference);
    }
}

/// The environment variables that give `instance` its launch values and its
/// world.
fn environment(
    instance: &ResolvedInstance,
    mut values: BTreeMap<String, String>,
) -> Result<BTreeMap<String, String>, RunError> {
    if let Some(world) = instance.world()
        && values.insert(WORLD_STARTUP.to_owned(), world.to_owned()).is_some()
    {
        return Err(RunError::PlanWorldSetTwice {
            instance: instance.name().to_owned(),
        });
    }
    values
        .into_iter()
        .map(|(key, value)| match LaunchKey::new(&key) {
            Ok(key) => Ok((key.env_name(), value)),
            Err(source) => Err(RunError::PlanLaunchKey {
                instance: instance.name().to_owned(),
                source,
            }),
        })
        .collect()
}

/// Every instance of `plan` with its executable, which `build` makes once for
/// each role the plan uses.
pub(super) fn build_roles(
    plan: &ResolvedPlan,
    mut build: impl FnMut(RuntimeRole) -> Result<PathBuf, RunError>,
) -> Result<Vec<InstanceLaunch<'_>>, RunError> {
    let mut built: Vec<(RuntimeRole, PathBuf)> = Vec::new();
    let mut launches = Vec::new();
    for instance in plan.instances() {
        let role = instance.role();
        let executable = match built.iter().find(|(of, _)| *of == role) {
            Some((_, executable)) => executable.clone(),
            None => {
                let executable = build(role)?;
                built.push((role, executable.clone()));
                executable
            }
        };
        launches.push(InstanceLaunch { instance, executable });
    }
    Ok(launches)
}

#[cfg(test)]
#[path = "../tests/plan/mod.rs"]
mod tests;
