//! A plan checked and expanded into the instances to start.

use std::collections::{BTreeMap, BTreeSet};

use acacia_asset::RuntimeRole;

use super::launch_text::{LaunchReference, LaunchText};
use super::{InstanceSpec, InstanceTarget, InstanceView, PlayPlan, PlayPlanError, validate_play_name};
use crate::manifest::check_project_relative_path;

/// The start of the launch keys only [`ResolvedInstance::launch_values`] sets.
const RESERVED_KEY_PREFIX: &str = "instance.";

/// A plan [`PlayPlan::resolve`] accepted: every reference names one of its
/// other instances, and some order starts them all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedPlan {
    instances: Vec<ResolvedInstance>,
}

impl ResolvedPlan {
    /// The instances in the written order, each count expanded in place.
    pub fn instances(&self) -> &[ResolvedInstance] {
        &self.instances
    }
}

/// One process of a [`ResolvedPlan`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedInstance {
    name: String,
    role: RuntimeRole,
    target: InstanceTarget,
    world: Option<String>,
    view: InstanceView,
    essential: bool,
    launch: BTreeMap<String, LaunchText>,
}

impl ResolvedInstance {
    /// The name no other instance of the plan has.
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn role(&self) -> RuntimeRole {
        self.role
    }

    pub fn target(&self) -> InstanceTarget {
        self.target
    }

    /// Project-relative path of the world to load; `None` means the
    /// supervisor's default for the role.
    pub fn world(&self) -> Option<&str> {
        self.world.as_deref()
    }

    pub fn view(&self) -> InstanceView {
        self.view
    }

    /// Whether the exit of this instance ends the whole plan.
    pub fn essential(&self) -> bool {
        self.essential
    }

    /// Every launch value of this instance, with `instance.name` and
    /// `instance.view` (`window` or `headless`) among them. `published` holds
    /// what each instance has published so far, by instance name, and
    /// `session` what the supervisor knows. The error is the first reference
    /// with no value there: the instance cannot start before it has one.
    pub fn launch_values(
        &self,
        published: &BTreeMap<String, BTreeMap<String, String>>,
        session: &BTreeMap<String, String>,
    ) -> Result<BTreeMap<String, String>, LaunchReference> {
        let mut values = BTreeMap::from([
            (format!("{RESERVED_KEY_PREFIX}name"), self.name.clone()),
            (format!("{RESERVED_KEY_PREFIX}view"), self.view.as_str().to_owned()),
        ]);
        for (key, text) in &self.launch {
            values.insert(key.clone(), text.fill(published, session)?);
        }
        Ok(values)
    }

    /// The instances this one waits for, each with the launch key that
    /// refers to it.
    fn awaited(&self) -> impl Iterator<Item = (&str, &str)> {
        self.launch
            .iter()
            .flat_map(|(key, text)| text.instances().map(move |instance| (key.as_str(), instance)))
    }
}

impl PlayPlan {
    /// Checks the plan, expands its counts and parses its references.
    pub fn resolve(&self) -> Result<ResolvedPlan, PlayPlanError> {
        let mut instances = Vec::new();
        for spec in &self.instances {
            let instance = spec.resolve()?;
            if spec.count == 1 {
                instances.push(instance);
            } else {
                instances.extend((1..=spec.count).map(|number| ResolvedInstance {
                    name: format!("{}-{number}", spec.name),
                    ..instance.clone()
                }));
            }
        }
        if instances.is_empty() {
            return Err(PlayPlanError::NoInstances);
        }
        check_references(&instances)?;
        match reference_cycle(&instances) {
            Some(members) => Err(PlayPlanError::ReferenceCycle { members }),
            None => Ok(ResolvedPlan { instances }),
        }
    }
}

impl InstanceSpec {
    /// The checks one instance needs on its own. The result has the name as
    /// written, whatever the count.
    fn resolve(&self) -> Result<ResolvedInstance, PlayPlanError> {
        let instance = || self.name.clone();
        validate_play_name(&self.name).map_err(|source| PlayPlanError::InvalidInstanceName {
            name: instance(),
            source,
        })?;
        if self.count == 0 {
            return Err(PlayPlanError::ZeroCount { instance: instance() });
        }
        let view = match (self.role, self.view) {
            (RuntimeRole::Server, Some(InstanceView::Window)) => {
                return Err(PlayPlanError::WindowedServer { instance: instance() });
            }
            (RuntimeRole::Server, _) => InstanceView::Headless,
            (RuntimeRole::Client, view) => view.unwrap_or(InstanceView::Window),
        };
        if self.role.is_server() && self.target == InstanceTarget::Web {
            return Err(PlayPlanError::WebServer { instance: instance() });
        }
        if let Some(world) = &self.world {
            check_project_relative_path(world).map_err(|reason| PlayPlanError::InvalidWorldPath {
                instance: instance(),
                world: world.clone(),
                reason,
            })?;
        }
        let mut launch = BTreeMap::new();
        for (key, text) in &self.launch {
            if key.is_empty() {
                return Err(PlayPlanError::EmptyLaunchKey { instance: instance() });
            }
            if key.starts_with(RESERVED_KEY_PREFIX) {
                return Err(PlayPlanError::ReservedLaunchKey {
                    instance: instance(),
                    key: key.clone(),
                });
            }
            let text = LaunchText::parse(text).map_err(|source| PlayPlanError::InvalidLaunchText {
                instance: instance(),
                key: key.clone(),
                source,
            })?;
            launch.insert(key.clone(), text);
        }
        Ok(ResolvedInstance {
            name: instance(),
            role: self.role,
            target: self.target,
            world: self.world.clone(),
            view,
            essential: self.essential,
            launch,
        })
    }
}

/// Every instance has a name of its own and refers only to others that exist.
fn check_references(instances: &[ResolvedInstance]) -> Result<(), PlayPlanError> {
    let mut names = BTreeSet::new();
    for instance in instances {
        if !names.insert(instance.name()) {
            return Err(PlayPlanError::DuplicateInstance {
                instance: instance.name.clone(),
            });
        }
    }
    for instance in instances {
        for (key, referenced) in instance.awaited() {
            if referenced == instance.name {
                return Err(PlayPlanError::SelfReference {
                    instance: instance.name.clone(),
                    key: key.to_owned(),
                });
            }
            if !names.contains(referenced) {
                return Err(PlayPlanError::UnknownInstance {
                    instance: instance.name.clone(),
                    key: key.to_owned(),
                    referenced: referenced.to_owned(),
                    existing: instances.iter().map(|instance| instance.name.clone()).collect(),
                });
            }
        }
    }
    Ok(())
}

/// The members of a reference cycle, each referring to the next and the last
/// to the first, or `None` when some order starts every instance. Every
/// reference must name an instance that exists.
fn reference_cycle(instances: &[ResolvedInstance]) -> Option<Vec<String>> {
    // Each round starts every instance that waits for none of those left, so
    // what stays is the cycles and the instances that wait for one.
    let mut waiting: BTreeSet<&str> = instances.iter().map(ResolvedInstance::name).collect();
    let waits_for = loop {
        let waits_for: BTreeMap<&str, &str> = instances
            .iter()
            .filter_map(|instance| {
                let (_, awaited) = instance.awaited().find(|(_, name)| waiting.contains(name))?;
                Some((instance.name(), awaited))
            })
            .collect();
        if waits_for.len() == waiting.len() {
            break waits_for;
        }
        waiting = waits_for.into_keys().collect();
    };
    let mut next = instances
        .iter()
        .map(ResolvedInstance::name)
        .find(|name| waits_for.contains_key(name))?;
    let mut path: Vec<&str> = Vec::new();
    loop {
        if let Some(start) = path.iter().position(|name| *name == next) {
            return Some(path[start..].iter().map(|name| (*name).to_owned()).collect());
        }
        path.push(next);
        next = waits_for[next];
    }
}
