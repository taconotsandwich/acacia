use std::{
    fmt,
    process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, ExitStatus},
    thread,
    time::{Duration, Instant},
};

use acacia_process_supervisor::{ProcessContainment, child_has_exited, wait_error_means_reaped};

use super::{ResourceCleanupFailure, ResourceCleanupObservation, ResourceCleanupReport};

#[cfg(test)]
#[path = "../tests/scenario/processes/mod.rs"]
mod tests;

const CONTAINMENT_DRAIN_TIMEOUT: Duration = Duration::from_secs(5);
const CONTAINMENT_DRAIN_POLL: Duration = Duration::from_millis(10);
const EXIT_WAIT_POLL: Duration = Duration::from_millis(10);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ScenarioProcessId(usize);

struct ProcessTree {
    name: String,
    pid: u32,
    child: Option<Child>,
    containment: ProcessContainment,
    root_reaped: bool,
    exit_status: Option<ExitStatus>,
    reap_observation_recorded: bool,
    drained: bool,
    reap_probe_failed: bool,
    drain_probe_failed: bool,
}

impl fmt::Debug for ProcessTree {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ProcessTree")
            .field("name", &self.name)
            .field("pid", &self.pid)
            .field("root_reaped", &self.root_reaped)
            .field("drained", &self.drained)
            .finish()
    }
}

/// Complete child-process roots owned by one acceptance scenario.
#[derive(Debug, Default)]
pub struct ScenarioProcessRegistry {
    roots: Vec<ProcessTree>,
    unproven_spawn_cleanups: Vec<ResourceCleanupFailure>,
    termination_attempted: bool,
    emergency_cleanup_attempted: bool,
}

impl ScenarioProcessRegistry {
    pub fn spawn(
        &mut self,
        name: impl Into<String>,
        command: &mut Command,
    ) -> Result<ScenarioProcessId, String> {
        let name = name.into();
        if name.is_empty() {
            return Err("scenario process name must not be empty".to_owned());
        }
        if self.roots.iter().any(|root| root.name == name) {
            return Err(format!(
                "scenario process root `{name}` was registered more than once"
            ));
        }
        if self.termination_attempted {
            return Err(format!(
                "scenario process root `{name}` cannot start after teardown began"
            ));
        }
        let (child, containment) = match ProcessContainment::spawn(command) {
            Ok(spawned) => spawned,
            Err(error) => {
                let message = format!("spawn scenario process root `{name}`: {error}");
                if !error.cleanup_complete() {
                    self.unproven_spawn_cleanups.push(ResourceCleanupFailure {
                        resource: name,
                        message: message.clone(),
                    });
                }
                return Err(message);
            }
        };
        let pid = child.id();
        let id = ScenarioProcessId(self.roots.len());
        self.roots.push(ProcessTree {
            name,
            pid,
            child: Some(child),
            containment,
            root_reaped: false,
            exit_status: None,
            reap_observation_recorded: false,
            drained: false,
            reap_probe_failed: false,
            drain_probe_failed: false,
        });
        Ok(id)
    }

    pub fn root_pid(&self, id: ScenarioProcessId) -> Result<u32, String> {
        self.root(id).map(|root| root.pid)
    }

    pub fn take_stdin(&mut self, id: ScenarioProcessId) -> Result<Option<ChildStdin>, String> {
        Ok(self.child_mut(id)?.stdin.take())
    }

    pub fn take_stdout(&mut self, id: ScenarioProcessId) -> Result<Option<ChildStdout>, String> {
        Ok(self.child_mut(id)?.stdout.take())
    }

    pub fn take_stderr(&mut self, id: ScenarioProcessId) -> Result<Option<ChildStderr>, String> {
        Ok(self.child_mut(id)?.stderr.take())
    }

    pub fn root_has_exited(&mut self, id: ScenarioProcessId) -> Result<bool, String> {
        if self.root(id)?.root_reaped {
            return Ok(true);
        }
        child_has_exited(self.child_mut(id)?)
            .map_err(|error| format!("inspect scenario process identifier {}: {error}", id.0))
    }

    pub(crate) fn containment_is_empty(&self, id: ScenarioProcessId) -> Result<bool, String> {
        let root = self.root(id)?;
        root.containment.is_empty().map_err(|error| {
            format!(
                "inspect containment for scenario process identifier {}: {error}",
                id.0
            )
        })
    }

    pub fn wait_for_exit(
        &mut self,
        id: ScenarioProcessId,
        timeout: Duration,
    ) -> Result<ExitStatus, String> {
        if timeout.is_zero() {
            return Err("scenario process exit timeout must be greater than zero".to_owned());
        }
        let deadline = Instant::now()
            .checked_add(timeout)
            .ok_or_else(|| format!("scenario process exit timeout {timeout:?} is too large"))?;
        let root = self
            .roots
            .get_mut(id.0)
            .ok_or_else(|| format!("unknown scenario process identifier {}", id.0))?;
        if let Some(status) = root.exit_status {
            return Ok(status);
        }
        if root.child.is_none() {
            return Err(format!(
                "scenario process identifier {} was already reaped without an exit status",
                id.0
            ));
        }

        loop {
            let exited = child_has_exited(
                root.child
                    .as_mut()
                    .expect("unreaped scenario root must retain its child handle"),
            )
            .map_err(|error| {
                format!(
                    "inspect scenario process identifier {} while waiting for exit: {error}",
                    id.0
                )
            })?;
            if exited {
                let status = root
                    .child
                    .as_mut()
                    .expect("exited scenario root must retain its child handle")
                    .wait()
                    .map_err(|error| {
                        format!(
                            "reap scenario process identifier {} after observed exit: {error}",
                            id.0
                        )
                    })?;
                root.child = None;
                root.root_reaped = true;
                root.exit_status = Some(status);
                return Ok(status);
            }

            let now = Instant::now();
            if now >= deadline {
                return Err(format!(
                    "scenario process identifier {} did not exit within {timeout:?}",
                    id.0
                ));
            }
            thread::sleep(EXIT_WAIT_POLL.min(deadline.duration_since(now)));
        }
    }

    fn root(&self, id: ScenarioProcessId) -> Result<&ProcessTree, String> {
        self.roots
            .get(id.0)
            .ok_or_else(|| format!("unknown scenario process identifier {}", id.0))
    }

    fn child_mut(&mut self, id: ScenarioProcessId) -> Result<&mut Child, String> {
        self.roots
            .get_mut(id.0)
            .ok_or_else(|| format!("unknown scenario process identifier {}", id.0))?
            .child
            .as_mut()
            .ok_or_else(|| format!("scenario process identifier {} was already reaped", id.0))
    }

    pub(super) fn terminate_all(&mut self) -> ResourceCleanupReport {
        self.termination_attempted = true;
        let mut report = ResourceCleanupReport::default();
        report
            .failures
            .extend(
                self.unproven_spawn_cleanups
                    .iter()
                    .map(|failure| ResourceCleanupFailure {
                        resource: failure.resource.clone(),
                        message: format!(
                            "spawned-process cleanup was not proven before registration: {}",
                            failure.message
                        ),
                    }),
            );
        for root in &mut self.roots {
            match root.containment.terminate() {
                Ok(()) => report.observations.push(ResourceCleanupObservation {
                    resource: root.name.clone(),
                    detail: format!("termination requested for root pid {}", root.pid),
                }),
                Err(error) => {
                    report.failures.push(ResourceCleanupFailure {
                        resource: root.name.clone(),
                        message: format!(
                            "terminate containment for root pid {}: {error}",
                            root.pid
                        ),
                    });
                    if let Some(child) = root.child.as_mut() {
                        match child.kill() {
                            Ok(()) => report.observations.push(ResourceCleanupObservation {
                                resource: root.name.clone(),
                                detail: format!(
                                    "fallback root kill requested for pid {}",
                                    root.pid
                                ),
                            }),
                            Err(kill_error) => report.failures.push(ResourceCleanupFailure {
                                resource: root.name.clone(),
                                message: format!(
                                    "fallback kill root pid {}: {kill_error}",
                                    root.pid
                                ),
                            }),
                        }
                    }
                }
            }
        }
        if self.roots.is_empty() {
            report.observations.push(ResourceCleanupObservation {
                resource: "process-registry".to_owned(),
                detail: "no process trees were registered".to_owned(),
            });
        }
        report
    }

    pub(super) fn reap_all(&mut self) -> ResourceCleanupReport {
        let mut report = ResourceCleanupReport::default();
        report
            .failures
            .extend(
                self.unproven_spawn_cleanups
                    .iter()
                    .map(|failure| ResourceCleanupFailure {
                        resource: failure.resource.clone(),
                        message: format!(
                            "spawned-process cleanup remains unproven: {}",
                            failure.message
                        ),
                    }),
            );
        if !self.termination_attempted && self.roots.iter().any(|root| root.child.is_some()) {
            report.failures.push(ResourceCleanupFailure {
                resource: "process-registry".to_owned(),
                message: "process roots cannot be reaped before termination is attempted"
                    .to_owned(),
            });
            return report;
        }
        let deadline = Instant::now() + CONTAINMENT_DRAIN_TIMEOUT;
        while !self.cleanup_settled() && Instant::now() < deadline {
            for root in &mut self.roots {
                if root.root_reaped && !root.reap_observation_recorded {
                    if let Some(status) = root.exit_status {
                        report.observations.push(ResourceCleanupObservation {
                            resource: root.name.clone(),
                            detail: format!(
                                "reaped root pid {} with previously observed status {status}",
                                root.pid
                            ),
                        });
                        root.reap_observation_recorded = true;
                    }
                }
                if let Some(child) = root.child.as_mut() {
                    match child_has_exited(child) {
                        Ok(true) => match child.wait() {
                            Ok(status) => {
                                root.child = None;
                                root.root_reaped = true;
                                root.exit_status = Some(status);
                                root.reap_observation_recorded = true;
                                report.observations.push(ResourceCleanupObservation {
                                    resource: root.name.clone(),
                                    detail: format!(
                                        "reaped root pid {} with status {status}",
                                        root.pid
                                    ),
                                });
                            }
                            Err(error) if wait_error_means_reaped(&error) => {
                                root.child = None;
                                root.reap_probe_failed = true;
                                report.failures.push(ResourceCleanupFailure {
                                    resource: root.name.clone(),
                                    message: format!(
                                        "root pid {} was reaped outside the scenario registry; \
                                         exit status is unavailable",
                                        root.pid
                                    ),
                                });
                            }
                            Err(error) => {
                                root.reap_probe_failed = true;
                                report.failures.push(ResourceCleanupFailure {
                                    resource: root.name.clone(),
                                    message: format!("reap root pid {}: {error}", root.pid),
                                });
                            }
                        },
                        Ok(false) => {}
                        Err(error) if wait_error_means_reaped(&error) => {
                            root.child = None;
                            root.reap_probe_failed = true;
                            report.failures.push(ResourceCleanupFailure {
                                resource: root.name.clone(),
                                message: format!(
                                    "root pid {} was reaped outside the scenario registry; \
                                     exit status is unavailable",
                                    root.pid
                                ),
                            });
                        }
                        Err(error) if !root.reap_probe_failed => {
                            root.reap_probe_failed = true;
                            report.failures.push(ResourceCleanupFailure {
                                resource: root.name.clone(),
                                message: format!("inspect root pid {} exit: {error}", root.pid),
                            });
                        }
                        Err(_) => {}
                    }
                }
                if root.child.is_none() && !root.drained && !root.drain_probe_failed {
                    match root.containment.is_empty() {
                        Ok(true) => {
                            root.drained = true;
                            report.observations.push(ResourceCleanupObservation {
                                resource: root.name.clone(),
                                detail: format!(
                                    "process containment for root pid {} is empty",
                                    root.pid
                                ),
                            });
                        }
                        Ok(false) => {}
                        Err(error) => {
                            root.drain_probe_failed = true;
                            report.failures.push(ResourceCleanupFailure {
                                resource: root.name.clone(),
                                message: format!(
                                    "inspect containment for root pid {}: {error}",
                                    root.pid
                                ),
                            });
                        }
                    }
                }
            }
            if !self.cleanup_settled() {
                thread::sleep(CONTAINMENT_DRAIN_POLL);
            }
        }
        for root in &self.roots {
            if root.child.is_some() && !root.reap_probe_failed {
                report.failures.push(ResourceCleanupFailure {
                    resource: root.name.clone(),
                    message: format!(
                        "root pid {} did not exit before the shared reap deadline",
                        root.pid
                    ),
                });
            }
            if root.root_reaped && !root.drained && !root.drain_probe_failed {
                report.failures.push(ResourceCleanupFailure {
                    resource: root.name.clone(),
                    message: format!(
                        "containment for root pid {} did not become empty before the shared deadline",
                        root.pid
                    ),
                });
            }
        }
        if self.roots.is_empty() {
            report.observations.push(ResourceCleanupObservation {
                resource: "process-registry".to_owned(),
                detail: "no process roots required reaping".to_owned(),
            });
        }
        report
    }

    pub(super) fn all_reaped(&self) -> bool {
        self.unproven_spawn_cleanups.is_empty()
            && self
                .roots
                .iter()
                .all(|root| root.child.is_none() && root.root_reaped && root.drained)
    }

    fn cleanup_settled(&self) -> bool {
        self.roots.iter().all(|root| {
            let root_settled = root.root_reaped || root.reap_probe_failed;
            let containment_settled =
                root.drained || root.drain_probe_failed || root.child.is_some();
            root_settled && containment_settled
        })
    }

    pub(super) fn emergency_cleanup(&mut self) -> bool {
        if self.emergency_cleanup_attempted {
            return self.all_reaped();
        }
        self.emergency_cleanup_attempted = true;
        for root in &mut self.roots {
            root.reap_probe_failed = false;
            root.drain_probe_failed = false;
        }
        let _ = self.terminate_all();
        let _ = self.reap_all();
        self.all_reaped()
    }
}

impl Drop for ScenarioProcessRegistry {
    fn drop(&mut self) {
        let _ = self.emergency_cleanup();
    }
}
