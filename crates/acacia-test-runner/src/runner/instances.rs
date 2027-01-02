//! What a test asks of the games it starts beside its own: each a process of
//! its own, started, awaited and stopped between two frames of the test.

use std::{
    collections::BTreeMap,
    fs::File,
    io::Write,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

use acacia_test::{
    FailureKind, SourceLocation, TestCommand, TestFailure, TestInstanceEvent, TestInstanceSpec, TestLog, TestOptions,
};

use super::{
    case::CaseLog,
    games::{CANCELLATION_POLL, CaseGames, GameSet},
};
use crate::{TestTarget, plan::PlayPlans};

/// The folder of a case's artifacts that holds what its instances printed:
/// `<name>/<start>/output.log`, the starts of a name counted from 1.
const FOLDER: &str = "instances";

/// What a case's run gives the instances that its test starts.
pub(super) struct InstanceRun<'a> {
    pub(super) plans: &'a mut dyn PlayPlans,
    pub(super) options: &'a TestOptions,
    pub(super) target: TestTarget,
    pub(super) artifacts: &'a Path,
    pub(super) canceled: &'a AtomicBool,
}

/// A launch value that the test waits for.
struct Awaited {
    name: String,
    key: String,
    timeout_ms: u64,
    /// `None` for a limit past what a clock holds: the limit of the test ends
    /// the wait.
    deadline: Option<Instant>,
    source: Option<SourceLocation>,
}

/// What the games published and printed for the test, and what it waits for.
#[derive(Default)]
pub(super) struct Instances {
    /// What the worker is told with the next frame.
    events: Vec<TestInstanceEvent>,
    /// The launch values of each running game, by its name.
    published: BTreeMap<String, BTreeMap<String, String>>,
    awaited: Vec<Awaited>,
    /// How often each name was started.
    starts: BTreeMap<String, u32>,
    /// What each running instance of the test printed.
    outputs: BTreeMap<String, File>,
    /// Every file of `outputs` so far.
    output_paths: Vec<PathBuf>,
}

impl Instances {
    pub(super) fn tell(&mut self, event: TestInstanceEvent) {
        self.events.push(event);
    }

    /// What happened since the worker was told last.
    pub(super) fn take_events(&mut self) -> Vec<TestInstanceEvent> {
        std::mem::take(&mut self.events)
    }

    /// The files that hold what the instances of the test printed.
    pub(super) fn output_paths(&self) -> &[PathBuf] {
        &self.output_paths
    }

    pub(super) fn take_line(&mut self, instance: &str, text: &str, frame: u64, log: &mut CaseLog<'_>) {
        self.tell(TestInstanceEvent::Line {
            name: instance.to_owned(),
            text: text.to_owned(),
        });
        let Some(output) = self.outputs.get_mut(instance) else {
            return;
        };
        if let Err(error) = writeln!(output, "{text}") {
            self.outputs.remove(instance);
            log.relay(TestLog {
                frame,
                level: "warning".into(),
                message: format!("what '{instance}' prints from here on is not kept in its folder: {error}"),
            });
        }
    }

    pub(super) fn take_published(&mut self, instance: &str, key: &str, value: &str) {
        let values = self.published.entry(instance.to_owned()).or_default();
        values.insert(key.to_owned(), value.to_owned());
        self.tell(TestInstanceEvent::Published {
            name: instance.to_owned(),
            key: key.to_owned(),
            value: value.to_owned(),
        });
    }

    fn has_published(&self, name: &str, key: &str) -> bool {
        self.published.get(name).is_some_and(|values| values.contains_key(key))
    }

    /// Forget the game `name`, whose name another one may take.
    fn forget(&mut self, name: &str) {
        self.published.remove(name);
        self.outputs.remove(name);
        self.awaited.retain(|awaited| awaited.name != name);
    }

    /// Open the file for what the next game named `name` prints.
    fn open_output(&mut self, artifacts: &Path, name: &str) -> std::io::Result<()> {
        let start = self.starts.entry(name.to_owned()).or_default();
        *start += 1;
        let folder = artifacts.join(FOLDER).join(name).join(start.to_string());
        std::fs::create_dir_all(&folder)?;
        let path = folder.join("output.log");
        self.outputs.insert(name.to_owned(), File::create(&path)?);
        self.output_paths.push(path);
        Ok(())
    }
}

fn script(message: String) -> TestFailure {
    TestFailure::new(FailureKind::Script, message)
}

impl CaseGames {
    /// Do what the test asked of its instances in the last frame, in its order.
    /// What it cannot have fails it. The time that builds took, which the limit
    /// of the test leaves out.
    pub(super) fn carry_out(
        &mut self,
        commands: Vec<TestCommand>,
        run: &mut InstanceRun<'_>,
        frame: u64,
        log: &mut CaseLog<'_>,
    ) -> Duration {
        let mut paused = Duration::ZERO;
        for command in commands {
            if self.failure.is_some() {
                break;
            }
            let (outcome, source) = match command {
                TestCommand::SpawnInstance { spec, source } => {
                    (self.spawn(&spec, run).map(|built| paused += built), source)
                }
                TestCommand::StopInstance { name } => (self.stop_instance(&name, frame, log), None),
                TestCommand::AwaitLaunchValue {
                    name,
                    key,
                    timeout_ms,
                    source,
                } => {
                    let outcome = self.await_launch_value(name, key, timeout_ms, source.clone());
                    (outcome, source)
                }
                _ => continue,
            };
            if let Err(mut failure) = outcome {
                failure.source = source;
                self.failure = Some(failure);
            }
        }
        paused
    }

    /// Wait until every launch value that the test waits for is published. A
    /// value that is not within its own limit or by `limit`, the end of the
    /// test's own, fails the test. The end of a game that the test needed and a
    /// cancelled run end the wait as well.
    pub(super) fn await_instances(&mut self, limit: Instant, canceled: &AtomicBool, frame: u64, log: &mut CaseLog<'_>) {
        while self.failure.is_none() && !canceled.load(Ordering::Acquire) {
            let Instances { published, awaited, .. } = &mut self.instances;
            awaited.retain(|awaited| {
                !published
                    .get(&awaited.name)
                    .is_some_and(|values| values.contains_key(&awaited.key))
            });
            let awaited = &self.instances.awaited;
            if awaited.is_empty() {
                return;
            }
            let now = Instant::now();
            let due = |awaited: &&Awaited| awaited.deadline.is_some_and(|deadline| now >= deadline);
            if let Some(late) = awaited.iter().find(due) {
                let (name, key, timeout_ms) = (&late.name, &late.key, late.timeout_ms);
                let message = format!("the instance '{name}' did not publish '{key}' within {timeout_ms} ms");
                let mut failure = TestFailure::new(FailureKind::Timeout, self.with_last_lines(Some(name), message));
                failure.source = late.source.clone();
                self.failure = Some(failure);
                return;
            }
            if now >= limit {
                let Awaited { name, key, source, .. } = &awaited[0];
                let message =
                    format!("the instance '{name}' did not publish '{key}' before the time limit of the test");
                let mut failure = TestFailure::new(FailureKind::Timeout, self.with_last_lines(Some(name), message));
                failure.source = source.clone();
                self.failure = Some(failure);
                return;
            }
            let first = awaited.iter().filter_map(|awaited| awaited.deadline).min();
            let until = first.map_or(limit, |deadline| deadline.min(limit));
            let wait = until.saturating_duration_since(now).min(CANCELLATION_POLL);
            self.next_event(wait, frame, log);
        }
    }

    fn is_running(&self, name: &str) -> bool {
        self.sets.iter().any(|set| set.names.iter().any(|game| game == name))
    }

    /// Build and start the game of `spec`. How long the build took.
    fn spawn(&mut self, spec: &TestInstanceSpec, run: &mut InstanceRun<'_>) -> Result<Duration, TestFailure> {
        let name = &spec.name;
        if run.target != TestTarget::Native {
            return Err(TestFailure::new(
                FailureKind::Capability,
                format!(
                    "the instance '{name}' runs on this computer, and only a native test starts one; run the test \
                     with the target native, not {}",
                    run.target.as_str()
                ),
            ));
        }
        if self.is_running(name) || *name == run.options.instance {
            return Err(script(format!(
                "an instance named '{name}' is running; stop it before another one takes its name"
            )));
        }
        let (running, limit) = (
            self.sets.iter().filter(|set| set.spawned).count(),
            run.options.max_instances,
        );
        if u32::try_from(running).is_ok_and(|running| running >= limit) {
            return Err(script(format!(
                "the instance '{name}' would be one more than the {limit} that max_instances lets the test run at \
                 one time; stop one first or raise max_instances"
            )));
        }
        let began = Instant::now();
        let start = run.plans.build_instance(spec, run.canceled)?;
        let built = began.elapsed();
        self.last_lines.remove(name);
        self.instances.forget(name);
        self.instances.open_output(run.artifacts, name).map_err(|error| {
            let message = format!("the folder of the instance '{name}' could not be made: {error}");
            TestFailure::new(FailureKind::Infrastructure, message)
        })?;
        self.sets.push(GameSet::new(start()?, vec![name.clone()], true));
        self.instances.tell(TestInstanceEvent::Started {
            name: name.clone(),
            role: spec.role,
        });
        Ok(built)
    }

    fn stop_instance(&mut self, name: &str, frame: u64, log: &mut CaseLog<'_>) -> Result<(), TestFailure> {
        let started = |set: &GameSet| set.spawned && set.names.iter().any(|game| game == name);
        let Some(index) = self.sets.iter().position(started) else {
            return Err(script(if self.is_running(name) {
                format!("'{name}' is a game of the plan, which ends with the test; a test stops an instance it started")
            } else {
                format!("no instance named '{name}' is running, so none can be stopped")
            }));
        };
        self.end_set(index, frame, log);
        self.instances.forget(name);
        self.instances
            .tell(TestInstanceEvent::Stopped { name: name.to_owned() });
        Ok(())
    }

    fn await_launch_value(
        &mut self,
        name: String,
        key: String,
        timeout_ms: u64,
        source: Option<SourceLocation>,
    ) -> Result<(), TestFailure> {
        if !self.is_running(&name) {
            return Err(script(format!(
                "no instance named '{name}' is running, so none publishes '{key}'"
            )));
        }
        if !self.instances.has_published(&name, &key) {
            let deadline = Instant::now().checked_add(Duration::from_millis(timeout_ms));
            self.instances.awaited.push(Awaited {
                name,
                key,
                timeout_ms,
                deadline,
                source,
            });
        }
        Ok(())
    }
}
