//! What a run of a Play plan needs before it starts anything: the plan, what
//! each instance runs, and the launch values that start it.

use std::{collections::BTreeMap, path::PathBuf};

use acacia_app::engine::LaunchKey;
use acacia_asset::RuntimeRole;
use acacia_project::{
    manifest::{ManifestError, ProjectManifest},
    play_plan::{InstanceTarget, InstanceView, LaunchReference, ReferenceSource, ResolvedInstance, ResolvedPlan},
};
use acacia_web_bundle_server::HeadlessBrowserError;

use super::browser::launch_query;
use crate::error::RunError;

pub(super) mod companions;
pub(super) mod supervisor;

/// The launch value that names the world a game starts in.
const WORLD_STARTUP: &str = "world.startup";

/// The launch value that holds the name of an instance. A page has it in the
/// query of its address.
const INSTANCE_NAME: &str = "instance.name";

/// The session value that holds the origin of the server of the pages, such as
/// `http://127.0.0.1:41233`. It exists only in a plan with a web instance.
const WEB_ORIGIN: &str = "web.origin";

/// What each instance has published, by instance name and launch key.
type Published = BTreeMap<String, BTreeMap<String, String>>;

/// What the run itself knows before it starts an instance, by launch key.
type Session = BTreeMap<String, String>;

/// One instance of a plan with what the build made for it.
pub(super) struct InstanceLaunch<'a> {
    instance: &'a ResolvedInstance,
    /// The executable of a native instance, or the bundle directory of a web
    /// one.
    product: PathBuf,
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
    plan.instances()
        .iter()
        .try_for_each(|instance| check_instance(&plan, instance))?;
    Ok(plan)
}

/// Refuse an instance that this run could not start once the plan is built.
fn check_instance(plan: &ResolvedPlan, instance: &ResolvedInstance) -> Result<(), RunError> {
    let name = || instance.name().to_owned();
    if !is_web(instance) && !instance.role().is_server() && instance.view() == InstanceView::Headless {
        return Err(RunError::PlanHeadlessClient { instance: name() });
    }
    let session = if plan.instances().iter().any(is_web) {
        page_session(String::new())
    } else {
        Session::new()
    };
    let (missing, values) = missing_references(instance, &Published::new(), &session);
    for LaunchReference { source, key } in missing {
        if let ReferenceSource::Session = source {
            return Err(RunError::PlanSessionReference { instance: name(), key });
        }
    }
    if !is_web(instance) {
        return environment(instance, values).map(drop);
    }
    if instance.essential() {
        return Err(RunError::PlanWebEssential { instance: name() });
    }
    let world = instance.world().map(|_| "`world`");
    let world_value = || {
        values
            .contains_key(WORLD_STARTUP)
            .then_some("the launch value 'world.startup'")
    };
    if let Some(setting) = world.or_else(world_value) {
        return Err(RunError::PlanWebWorld {
            instance: name(),
            setting,
        });
    }
    page_query(instance, values).map(drop)
}

fn is_web(instance: &ResolvedInstance) -> bool {
    instance.target() == InstanceTarget::Web
}

/// Whether `instance` is a page in a window of the default browser, which
/// tells nobody when it is closed.
fn is_page_in_window(instance: &ResolvedInstance) -> bool {
    is_web(instance) && instance.view() == InstanceView::Window
}

/// The browser that the headless pages of `plan` run in, which `locate` finds,
/// or `None` for a plan without one.
pub(super) fn headless_browser(
    plan: &ResolvedPlan,
    locate: impl FnOnce() -> Result<PathBuf, HeadlessBrowserError>,
) -> Result<Option<PathBuf>, RunError> {
    let is_headless_page = |instance| is_web(instance) && !is_page_in_window(instance);
    if plan.instances().iter().any(is_headless_page) {
        Ok(Some(locate()?))
    } else {
        Ok(None)
    }
}

/// The session values of a plan whose pages come from `origin`.
fn page_session(origin: String) -> Session {
    Session::from([(WEB_ORIGIN.to_owned(), origin)])
}

/// Every reference of `instance` that has no value in `published` or `session`,
/// and the launch values with an empty text in place of each.
fn missing_references(
    instance: &ResolvedInstance,
    published: &Published,
    session: &Session,
) -> (Vec<LaunchReference>, BTreeMap<String, String>) {
    let mut published = published.clone();
    let mut session = session.clone();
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

/// The environment variables that give a native `instance` its launch values
/// and its world.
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
    let values = by_launch_key(instance, values)?;
    Ok(values.into_iter().map(|(key, value)| (key.env_name(), value)).collect())
}

/// The query that gives the page of a web `instance` its launch values.
fn page_query(instance: &ResolvedInstance, values: BTreeMap<String, String>) -> Result<String, RunError> {
    let values = by_launch_key(instance, values)?;
    Ok(launch_query(
        values.iter().map(|(key, value)| (key.as_str(), value.as_str())),
    ))
}

fn by_launch_key(
    instance: &ResolvedInstance,
    values: BTreeMap<String, String>,
) -> Result<BTreeMap<LaunchKey, String>, RunError> {
    values
        .into_iter()
        .map(|(key, value)| match LaunchKey::new(&key) {
            Ok(key) => Ok((key, value)),
            Err(source) => Err(RunError::PlanLaunchKey {
                instance: instance.name().to_owned(),
                source,
            }),
        })
        .collect()
}

/// What builds made for each pair of role and target.
#[derive(Default)]
struct Products(Vec<((RuntimeRole, InstanceTarget), PathBuf)>);

impl Products {
    /// What `instance` runs, which `build` makes for the first one of its role
    /// and target.
    fn of(
        &mut self,
        instance: &ResolvedInstance,
        build: impl FnOnce(RuntimeRole, InstanceTarget) -> Result<PathBuf, RunError>,
    ) -> Result<PathBuf, RunError> {
        let game = (instance.role(), instance.target());
        if let Some((_, product)) = self.0.iter().find(|(of, _)| *of == game) {
            return Ok(product.clone());
        }
        let product = build(game.0, game.1)?;
        self.0.push((game, product.clone()));
        Ok(product)
    }
}

/// Every instance of `plan` with what it runs, which `build` makes once for
/// each pair of role and target the plan uses.
pub(super) fn build_roles(
    plan: &ResolvedPlan,
    mut build: impl FnMut(RuntimeRole, InstanceTarget) -> Result<PathBuf, RunError>,
) -> Result<Vec<InstanceLaunch<'_>>, RunError> {
    let mut products = Products::default();
    plan.instances()
        .iter()
        .map(|instance| {
            let product = products.of(instance, &mut build)?;
            Ok(InstanceLaunch { instance, product })
        })
        .collect()
}

#[cfg(test)]
#[path = "../tests/plan/mod.rs"]
mod tests;
