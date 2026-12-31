//! Runs a Play plan without one of its instances, for a caller that runs the
//! game of that instance itself, such as a test in the place of a client, and
//! one game alone for a caller that starts it while it runs.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, Sender, channel},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use acacia_asset::RuntimeRole;
use acacia_build::{BuildProfile, EnvOverrides, TargetPlatform};
use acacia_project::{
    manifest::ProjectManifest,
    play_plan::{InstanceTarget, ReferenceSource, ResolvedInstance},
};
use acacia_web_bundle_server::HeadlessBrowser;

use super::{
    InstanceLaunch, Products, Published, Session, check_instance, headless_browser, is_page_in_window, is_web,
    missing_references, resolve_plan, supervisor::accompany,
};
use crate::{
    error::RunError,
    run::{SERVER_SHUTDOWN, browser, build_game},
};

/// A Play plan whose caller runs the game of one instance itself, in place of
/// the plan. The other instances are its companions.
pub struct CompanionPlan {
    replaced: ResolvedInstance,
    companions: Vec<ResolvedInstance>,
    /// The browser that the headless pages among the companions run in.
    headless_browser: Option<PathBuf>,
}

impl CompanionPlan {
    /// The plan `plan` of the project without its instance `replaced`. Refuses
    /// what [`cmd_run_plan`](crate::cmd_run_plan) refuses, and a plan that
    /// cannot run without that instance.
    pub fn resolve(manifest: &ProjectManifest, plan: &str, replaced: &str) -> Result<Self, RunError> {
        let resolved = resolve_plan(manifest, plan)?;
        let (own, companions): (Vec<_>, Vec<_>) = resolved
            .instances()
            .iter()
            .cloned()
            .partition(|instance| instance.name() == replaced);
        let Some(replaced) = own.into_iter().next() else {
            return Err(RunError::UnknownPlanInstance {
                plan: plan.to_owned(),
                instance: replaced.to_owned(),
                existing: companions.iter().map(|instance| instance.name().to_owned()).collect(),
            });
        };
        if is_web(&replaced) {
            return Err(RunError::PlanReplacedOnWeb {
                instance: replaced.name().to_owned(),
            });
        }
        for companion in &companions {
            let (missing, _) = missing_references(companion, &Published::new(), &Session::new());
            for reference in missing {
                if matches!(&reference.source, ReferenceSource::Instance(name) if name == replaced.name()) {
                    return Err(RunError::PlanReplacedReference {
                        instance: companion.name().to_owned(),
                        replaced: replaced.name().to_owned(),
                        key: reference.key,
                    });
                }
            }
        }
        Ok(Self {
            replaced,
            companions,
            headless_browser: headless_browser(&resolved, HeadlessBrowser::locate)?,
        })
    }

    /// The instance whose game the caller runs.
    pub fn replaced(&self) -> &ResolvedInstance {
        &self.replaced
    }

    /// Build what the companions run and `builds` does not hold yet, until
    /// `cancellation` is set.
    pub fn build(&self, builds: &mut GameBuilds, cancellation: &Arc<AtomicBool>) -> Result<CompanionLaunch, RunError> {
        let GameBuilds {
            project_dir,
            profile,
            target,
            overrides,
            products,
        } = builds;
        self.launch(products, |role, runs_on| {
            build_game(project_dir, *profile, *target, overrides, cancellation, role, runs_on)
        })
    }

    /// The companions with what they run, which `build` makes if `products`
    /// does not hold it.
    pub(super) fn launch(
        &self,
        products: &mut Products,
        mut build: impl FnMut(RuntimeRole, InstanceTarget) -> Result<PathBuf, RunError>,
    ) -> Result<CompanionLaunch, RunError> {
        let companions = self
            .companions
            .iter()
            .map(|instance| Ok((instance.clone(), products.of(instance, &mut build)?)))
            .collect::<Result<_, RunError>>()?;
        Ok(CompanionLaunch {
            replaced: Some(self.replaced.clone()),
            companions,
            headless_browser: self.headless_browser.clone(),
        })
    }
}

/// The games of a project that its Play plans run on this host, each pair of
/// role and target built once.
pub struct GameBuilds {
    project_dir: PathBuf,
    profile: BuildProfile,
    target: TargetPlatform,
    overrides: EnvOverrides,
    products: Products,
}

impl GameBuilds {
    /// No game of the project yet. `target` names this host.
    pub fn new(project_dir: &Path, profile: BuildProfile, target: TargetPlatform, overrides: EnvOverrides) -> Self {
        Self {
            project_dir: project_dir.to_owned(),
            profile,
            target,
            overrides,
            products: Products::default(),
        }
    }

    /// Build what the game `instance` runs, if no game of its role and target
    /// is held yet, until `cancellation` is set. The launch starts that game
    /// alone, beside a caller that replaces none: every launch value of the
    /// instance is a text without a reference. Refuses an instance that a plan
    /// of it alone would be refused for.
    pub fn build_instance(
        &mut self,
        instance: &ResolvedInstance,
        cancellation: &Arc<AtomicBool>,
    ) -> Result<CompanionLaunch, RunError> {
        check_instance(is_web(instance), instance)?;
        let headless_page = is_web(instance) && !is_page_in_window(instance);
        let headless_browser = headless_page.then(HeadlessBrowser::locate).transpose()?;
        let Self {
            project_dir,
            profile,
            target,
            overrides,
            products,
        } = self;
        CompanionLaunch::alone(instance, products, headless_browser, |role, runs_on| {
            build_game(project_dir, *profile, *target, overrides, cancellation, role, runs_on)
        })
    }
}

/// The companions of a plan, built and ready to start as often as needed.
#[derive(Clone)]
pub struct CompanionLaunch {
    /// The instance whose game the caller runs, if it runs one of the plan.
    replaced: Option<ResolvedInstance>,
    companions: Vec<(ResolvedInstance, PathBuf)>,
    headless_browser: Option<PathBuf>,
}

impl CompanionLaunch {
    /// The game `instance` alone, which `build` makes if `products` does not
    /// hold it.
    pub(super) fn alone(
        instance: &ResolvedInstance,
        products: &mut Products,
        headless_browser: Option<PathBuf>,
        build: impl FnOnce(RuntimeRole, InstanceTarget) -> Result<PathBuf, RunError>,
    ) -> Result<Self, RunError> {
        Ok(Self {
            replaced: None,
            companions: vec![(instance.clone(), products.of(instance, build)?)],
            headless_browser,
        })
    }

    /// The companions that a start runs, in the order of their plan.
    pub fn instances(&self) -> impl Iterator<Item = &ResolvedInstance> {
        self.companions.iter().map(|(instance, _)| instance)
    }

    /// Start a set of the companions of its own, each once what it refers to is
    /// published.
    pub fn start(&self) -> Result<Companions, RunError> {
        let (sender, events) = channel();
        let stopped = Arc::new(AtomicBool::new(false));
        let settle = Arc::new(AtomicBool::new(false));
        let launch = self.clone();
        let caller = Caller {
            stopped: Arc::clone(&stopped),
            settle: Arc::clone(&settle),
            events: sender,
        };
        let supervisor = thread::Builder::new()
            .name("acacia-plan-companions".into())
            .spawn(move || {
                let launches: Vec<InstanceLaunch> = launch
                    .companions
                    .iter()
                    .map(|(instance, product)| InstanceLaunch {
                        instance,
                        product: product.clone(),
                    })
                    .collect();
                accompany(
                    &launches,
                    launch.replaced.as_ref(),
                    &browser::open_page,
                    launch.headless_browser.as_deref(),
                    SERVER_SHUTDOWN,
                    &caller,
                );
            })?;
        Ok(Companions {
            events,
            stopped,
            settle,
            supervisor: Some(supervisor),
        })
    }
}

/// What the supervisor of some companions knows of their caller.
pub(super) struct Caller {
    /// Set once the companions shall end.
    pub(super) stopped: Arc<AtomicBool>,
    /// Set to ask for [`CompanionEvent::Settled`].
    pub(super) settle: Arc<AtomicBool>,
    pub(super) events: Sender<CompanionEvent>,
}

/// What happens to the companions of a game.
///
/// It has no `Debug` form: a launch value can be a secret.
pub enum CompanionEvent {
    /// A line that `instance` printed, or that the run says about it.
    Line { instance: String, text: String },
    /// A launch value that `instance` published. The line that shows its key
    /// follows.
    Published {
        instance: String,
        key: String,
        value: String,
    },
    /// Everything the replaced instance refers to has a value. Its game starts
    /// with these environment variables.
    Ready { environment: BTreeMap<String, String> },
    /// The companions end, because the caller's game cannot go on with them:
    /// one failed, an essential one ended, or one ended without a value that
    /// is waited for. The lines of the others until they end can follow.
    Ended(RunError),
    /// The answer to [`Companions::settle`].
    Settled,
}

/// The running companions of a game. Dropping them ends them.
pub struct Companions {
    events: Receiver<CompanionEvent>,
    stopped: Arc<AtomicBool>,
    settle: Arc<AtomicBool>,
    supervisor: Option<JoinHandle<()>>,
}

impl Companions {
    /// What happened next, after waiting up to `wait` for it.
    pub fn next_event(&self, wait: Duration) -> Option<CompanionEvent> {
        self.events.recv_timeout(wait).ok()
    }

    /// Ask for [`CompanionEvent::Settled`], which comes once the end of every
    /// companion that ended before this call has been told. A caller whose game
    /// is over learns that way whether one failed while it ran.
    /// [`CompanionEvent::Ended`] comes in its place if one did.
    pub fn settle(&self) {
        self.settle.store(true, Ordering::Release);
    }

    /// End every companion, as the end of a plan run does, and return once none
    /// runs. What they printed until then can still be taken.
    pub fn stop(&mut self) {
        self.stopped.store(true, Ordering::Release);
        if let Some(supervisor) = self.supervisor.take() {
            let _ = supervisor.join();
        }
    }
}

impl Drop for Companions {
    fn drop(&mut self) {
        self.stop();
    }
}
