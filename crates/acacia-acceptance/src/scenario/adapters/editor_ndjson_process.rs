use std::{
    cell::RefCell,
    fmt,
    fs::{File, OpenOptions},
    io::{BufRead, BufReader, Read as _, Write as _},
    os::unix::fs::OpenOptionsExt as _,
    path::{Path, PathBuf},
    process::{ChildStdin, ChildStdout, Command, Stdio},
    rc::Rc,
    sync::mpsc::{self, Receiver, RecvTimeoutError},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use acacia_editor_protocol::{EditorHostRequest, EditorHostResponse};

use super::{
    InstalledAdapterReport, InstalledClockControl, InstalledRandomnessControl,
    ScenarioAdapterResources, prepare_command_environment, set_controlled_command_path,
};
use crate::{
    CapabilityExecutionDecision, CapabilityProbeLease, ClockControl, FixtureIdentity,
    FixtureWorkspace, RandomnessControl, ScenarioAdapter, ScenarioCapability, ScenarioProcessId,
    ScenarioProcessRegistry,
    executable_artifact::{ExecutableRole, HostedExecutableArtifact, RequiredExecutableArtifact},
    scenario::{ScenarioScope, read_bounded_regular_file},
};

const CHILD_EXIT_TIMEOUT: Duration = Duration::from_secs(60);
const DESCENDANT_EXIT_GRACE: Duration = Duration::from_millis(250);
const POLL_INTERVAL: Duration = Duration::from_millis(10);
const RESOURCE_NAME: &str = "editor-ndjson-process";
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_RESPONSE_BYTES: u64 = 1024 * 1024;
const MAX_STDERR_BYTES: u64 = 1024 * 1024;

type ResponseReceiver = Receiver<Result<String, String>>;

struct EditorNdjsonProcessState {
    fixture_identity: FixtureIdentity,
    workspace: Option<FixtureWorkspace>,
    retained_cli: RequiredExecutableArtifact,
    hosted_cli: HostedExecutableArtifact,
    retained_import_worker: RequiredExecutableArtifact,
    hosted_import_worker: HostedExecutableArtifact,
    unix_host: CapabilityProbeLease,
    containment: CapabilityProbeLease,
    process: ScenarioProcessId,
    stdin: Option<ChildStdin>,
    responses: Option<ResponseReceiver>,
    reader: Option<JoinHandle<()>>,
    stderr_path: PathBuf,
    finished: bool,
    closed: bool,
}

impl EditorNdjsonProcessState {
    fn validate_code(&self) -> Result<(), String> {
        self.unix_host
            .unix_editor_host()
            .map_err(|error| format!("validate retained Unix-editor lease: {error}"))?;
        self.containment
            .validate_complete_descendant_containment()
            .map_err(|error| format!("validate retained process-containment lease: {error}"))?;
        self.retained_cli
            .validate_unchanged()
            .map_err(|error| format!("validate retained Acacia CLI: {error}"))?;
        self.hosted_cli
            .validate_unchanged(&self.retained_cli)
            .map_err(|error| format!("validate hosted Acacia CLI: {error}"))?;
        self.retained_import_worker
            .validate_unchanged()
            .map_err(|error| format!("validate retained editor import worker: {error}"))?;
        self.hosted_import_worker
            .validate_unchanged(&self.retained_import_worker)
            .map_err(|error| format!("validate hosted editor import worker: {error}"))
    }

    fn validate_open(&self) -> Result<(), String> {
        if self.closed {
            return Err("scenario editor-ndjson-process adapter is closed".to_owned());
        }
        if self.finished {
            return Err("scenario editor-ndjson-process already finished".to_owned());
        }
        self.validate_code()
    }

    fn stderr_bytes(&self) -> Result<Vec<u8>, String> {
        read_bounded_regular_file(&self.stderr_path, MAX_STDERR_BYTES, "editor NDJSON stderr")
    }

    fn stderr_diagnostic(&self) -> String {
        match self.stderr_bytes() {
            Ok(bytes) if bytes.is_empty() => "editor NDJSON stderr was empty".to_owned(),
            Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            Err(error) => format!("editor NDJSON stderr could not be read: {error}"),
        }
    }

    fn finish_reader(&mut self) -> Result<(), String> {
        drop(self.responses.take());
        let Some(reader) = self.reader.take() else {
            return Ok(());
        };
        reader.join().map_err(|payload| {
            format!(
                "join editor NDJSON response reader: {}",
                panic_text(payload)
            )
        })
    }

    fn close(&mut self) -> Result<(), String> {
        if self.closed {
            return Err("scenario editor-ndjson-process adapter was already closed".to_owned());
        }
        self.stdin.take();
        self.finish_reader()?;
        self.validate_code()?;
        let stderr = self.stderr_bytes()?;
        if !stderr.is_empty() {
            return Err(format!(
                "editor NDJSON child emitted unexpected stderr:\n{}",
                String::from_utf8_lossy(&stderr)
            ));
        }
        let workspace = self
            .workspace
            .take()
            .ok_or_else(|| "editor NDJSON workspace was already removed".to_owned())?;
        workspace
            .remove()
            .map_err(|error| format!("remove editor NDJSON workspace: {error}"))?;
        self.fixture_identity
            .validate_current_source()
            .map_err(|error| format!("revalidate editor fixture source: {error}"))?;
        self.closed = true;
        Ok(())
    }
}

pub struct EditorNdjsonProcessAdapter {
    state: Rc<RefCell<EditorNdjsonProcessState>>,
    filesystem_root: PathBuf,
}

impl fmt::Debug for EditorNdjsonProcessAdapter {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (open, finished, process) = self
            .state
            .try_borrow()
            .map_or((false, false, None), |state| {
                (!state.closed, state.finished, Some(state.process))
            });
        formatter
            .debug_struct("EditorNdjsonProcessAdapter")
            .field("filesystem_root", &self.filesystem_root)
            .field("open", &open)
            .field("finished", &finished)
            .field("process", &process)
            .finish()
    }
}

impl EditorNdjsonProcessAdapter {
    pub(in crate::scenario) fn install(
        clock: ClockControl,
        randomness: RandomnessControl,
        fixture_identity: &FixtureIdentity,
        decision: &CapabilityExecutionDecision,
        processes: &mut ScenarioProcessRegistry,
        resources: &mut ScenarioAdapterResources,
    ) -> Result<Self, String> {
        if clock != ClockControl::None {
            return Err("editor-ndjson-process has no clock consumer or readback".to_owned());
        }
        if randomness != RandomnessControl::None {
            return Err("editor-ndjson-process has no random-seed consumer or readback".to_owned());
        }
        let (unix_host, containment) = exact_leases(decision)?;
        unix_host
            .unix_editor_host()
            .map_err(|error| format!("validate Unix-editor lease: {error}"))?;
        containment
            .validate_complete_descendant_containment()
            .map_err(|error| format!("validate process-containment lease: {error}"))?;

        let workspace = FixtureWorkspace::copy_from_identity(fixture_identity)
            .map_err(|error| format!("copy independent editor NDJSON fixture: {error}"))?;
        let filesystem_root = workspace.working_root().to_owned();
        let scenario_root = workspace.scenario_root().to_owned();
        let retained_cli = resources
            .executables()
            .capture(ExecutableRole::AcaciaCli)
            .map_err(|error| format!("capture exact Acacia CLI: {error}"))?;
        let retained_import_worker = resources
            .executables()
            .capture(ExecutableRole::ImportWorker)
            .map_err(|error| format!("capture exact editor import worker: {error}"))?;
        let hosted_cli = retained_cli
            .copy_into(&scenario_root)
            .map_err(|error| format!("host exact Acacia CLI: {error}"))?;
        let hosted_import_worker = retained_import_worker
            .copy_into(&scenario_root)
            .map_err(|error| format!("host exact editor import worker: {error}"))?;
        let stderr_path = scenario_root.join("editor-ndjson.stderr");
        let stderr = create_stderr_capture(&stderr_path)?;
        let mut command = editor_command(
            hosted_cli.canonical_path(),
            hosted_import_worker.canonical_path(),
            &filesystem_root,
            stderr,
        )?;
        let process = processes.spawn(RESOURCE_NAME, &mut command)?;
        let stdin = processes
            .take_stdin(process)?
            .ok_or_else(|| "editor NDJSON child did not expose piped stdin".to_owned())?;
        let stdout = processes
            .take_stdout(process)?
            .ok_or_else(|| "editor NDJSON child did not expose piped stdout".to_owned())?;
        let (sender, responses) = mpsc::sync_channel(1);
        let reader = spawn_response_reader(stdout, sender)?;

        let state = Rc::new(RefCell::new(EditorNdjsonProcessState {
            fixture_identity: fixture_identity.clone(),
            workspace: Some(workspace),
            retained_cli,
            hosted_cli,
            retained_import_worker,
            hosted_import_worker,
            unix_host: unix_host.clone(),
            containment: containment.clone(),
            process,
            stdin: Some(stdin),
            responses: Some(responses),
            reader: Some(reader),
            stderr_path,
            finished: false,
            closed: false,
        }));
        let close_state = Rc::clone(&state);
        resources.register(RESOURCE_NAME, move || {
            let mut state = close_state.try_borrow_mut().map_err(|_| {
                "scenario editor NDJSON process is still borrowed during close".to_owned()
            })?;
            state.close()
        })?;
        Ok(Self {
            state,
            filesystem_root,
        })
    }

    #[must_use]
    pub fn installation(&self) -> InstalledAdapterReport {
        InstalledAdapterReport::observed(
            ScenarioAdapter::EditorNdjsonProcess,
            self.filesystem_root.clone(),
            InstalledAdapterReport::INDEPENDENT_FIXTURE_COPY,
            InstalledClockControl::None,
            InstalledRandomnessControl::None,
        )
    }

    #[must_use]
    pub fn filesystem_root(&self) -> &Path {
        &self.filesystem_root
    }

    fn request(
        &self,
        processes: &mut ScenarioProcessRegistry,
        request: &EditorHostRequest,
    ) -> Result<EditorHostResponse, String> {
        let mut state = self
            .state
            .try_borrow_mut()
            .map_err(|_| "scenario editor NDJSON process is already borrowed".to_owned())?;
        state.validate_open()?;
        if processes.root_has_exited(state.process)? {
            return Err(format!(
                "editor NDJSON child exited before its next request\n{}",
                state.stderr_diagnostic()
            ));
        }
        let encoded = acacia_editor_protocol::encode_request(request)
            .map_err(|error| format!("encode reviewed editor NDJSON request: {error}"))?;
        let stdin = state
            .stdin
            .as_mut()
            .ok_or_else(|| "editor NDJSON stdin is not open".to_owned())?;
        stdin
            .write_all(encoded.as_bytes())
            .map_err(|error| format!("write editor NDJSON request: {error}"))?;
        stdin
            .write_all(b"\n")
            .map_err(|error| format!("terminate editor NDJSON request: {error}"))?;
        stdin
            .flush()
            .map_err(|error| format!("flush editor NDJSON request: {error}"))?;
        let response = state
            .responses
            .as_ref()
            .ok_or_else(|| "editor NDJSON response reader is not open".to_owned())?;
        let line = match response.recv_timeout(RESPONSE_TIMEOUT) {
            Ok(Ok(line)) => line,
            Ok(Err(error)) => {
                return Err(format!("{error}\n{}", state.stderr_diagnostic()));
            }
            Err(RecvTimeoutError::Timeout) => {
                return Err(format!(
                    "editor NDJSON response timed out after {RESPONSE_TIMEOUT:?}\n{}",
                    state.stderr_diagnostic()
                ));
            }
            Err(RecvTimeoutError::Disconnected) => {
                return Err(format!(
                    "editor NDJSON response reader disconnected\n{}",
                    state.stderr_diagnostic()
                ));
            }
        };
        acacia_editor_protocol::decode_response(&line)
            .map_err(|error| format!("decode editor NDJSON response `{line}`: {error}"))
    }

    fn finish(&self, processes: &mut ScenarioProcessRegistry) -> Result<(), String> {
        let mut state = self
            .state
            .try_borrow_mut()
            .map_err(|_| "scenario editor NDJSON process is already borrowed".to_owned())?;
        state.validate_open()?;
        state.stdin.take();
        let status = processes
            .wait_for_exit(state.process, CHILD_EXIT_TIMEOUT)
            .map_err(|error| format!("{error}\n{}", state.stderr_diagnostic()))?;
        if !status.success() {
            return Err(format!(
                "editor NDJSON child failed with {status}\n{}",
                state.stderr_diagnostic()
            ));
        }
        wait_for_containment_empty(processes, state.process, DESCENDANT_EXIT_GRACE)?;
        state.finish_reader()?;
        let stderr = state.stderr_bytes()?;
        if !stderr.is_empty() {
            return Err(format!(
                "editor NDJSON child emitted unexpected stderr:\n{}",
                String::from_utf8_lossy(&stderr)
            ));
        }
        state.validate_code()?;
        state.finished = true;
        Ok(())
    }

    pub fn validate_executables(&self) -> Result<(), String> {
        let state = self
            .state
            .try_borrow()
            .map_err(|_| "scenario editor NDJSON process is mutably borrowed".to_owned())?;
        if state.closed {
            return Err("scenario editor-ndjson-process adapter is closed".to_owned());
        }
        state.validate_code()
    }
}

fn create_stderr_capture(path: &Path) -> Result<File, String> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
        .map_err(|error| {
            format!(
                "create editor NDJSON stderr capture `{}`: {error}",
                path.display()
            )
        })
}

fn editor_command(
    cli: &Path,
    import_worker: &Path,
    filesystem_root: &Path,
    stderr: File,
) -> Result<Command, String> {
    let mut command = Command::new(cli);
    command
        .arg("internal")
        .arg("editor")
        .arg("--project")
        .arg(filesystem_root)
        .arg("session");
    prepare_command_environment(&mut command, filesystem_root)?;
    set_controlled_command_path(&mut command, &[])?;
    command
        .env(
            ExecutableRole::ImportWorker.environment_variable(),
            import_worker,
        )
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::from(stderr));
    Ok(command)
}

fn spawn_response_reader(
    stdout: ChildStdout,
    sender: mpsc::SyncSender<Result<String, String>>,
) -> Result<JoinHandle<()>, String> {
    thread::Builder::new()
        .name("acacia-acceptance-editor-ndjson-reader".to_owned())
        .spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                let response = read_response_line(&mut reader);
                let finished = response.is_err();
                let response = match response {
                    Err(error) if error.is_empty() => Err(
                        "editor NDJSON process closed stdout before another response".to_owned(),
                    ),
                    other => other,
                };
                if sender.send(response).is_err() || finished {
                    break;
                }
            }
        })
        .map_err(|error| format!("start editor NDJSON response reader: {error}"))
}

fn read_response_line(reader: &mut impl BufRead) -> Result<String, String> {
    let mut bytes = Vec::new();
    let read = reader
        .by_ref()
        .take(MAX_RESPONSE_BYTES + 1)
        .read_until(b'\n', &mut bytes)
        .map_err(|error| format!("read editor NDJSON response: {error}"))?;
    if read == 0 {
        return Err(String::new());
    }
    if bytes.len() as u64 > MAX_RESPONSE_BYTES {
        return Err(format!(
            "editor NDJSON response exceeds the {MAX_RESPONSE_BYTES}-byte limit"
        ));
    }
    if bytes.last() != Some(&b'\n') {
        return Err("editor NDJSON response is not newline-terminated".to_owned());
    }
    bytes.pop();
    if bytes.last() == Some(&b'\r') {
        bytes.pop();
    }
    if bytes.is_empty() {
        return Err("editor NDJSON process emitted an empty response line".to_owned());
    }
    String::from_utf8(bytes)
        .map_err(|error| format!("editor NDJSON response is not UTF-8: {error}"))
}

fn wait_for_containment_empty(
    processes: &ScenarioProcessRegistry,
    process: ScenarioProcessId,
    timeout: Duration,
) -> Result<(), String> {
    let deadline = Instant::now()
        .checked_add(timeout)
        .ok_or_else(|| format!("editor NDJSON containment grace {timeout:?} is too large"))?;
    loop {
        if processes.containment_is_empty(process)? {
            return Ok(());
        }
        let now = Instant::now();
        if now >= deadline {
            return Err(format!(
                "editor NDJSON child exited while descendants remained after {timeout:?}"
            ));
        }
        thread::sleep(POLL_INTERVAL.min(deadline.duration_since(now)));
    }
}

fn exact_leases(
    decision: &CapabilityExecutionDecision,
) -> Result<(&CapabilityProbeLease, &CapabilityProbeLease), String> {
    if !decision.qualifies_execution() {
        return Err(format!(
            "editor-ndjson-process requires an available capability decision, observed {:?}",
            decision.status()
        ));
    }
    let mut unix_host = None;
    let mut containment = None;
    let mut unexpected = Vec::new();
    for lease in decision.available_leases() {
        match lease.capability() {
            ScenarioCapability::UnixEditorHost if unix_host.replace(lease).is_none() => {}
            ScenarioCapability::CompleteDescendantContainment
                if containment.replace(lease).is_none() => {}
            capability => unexpected.push(capability.as_str()),
        }
    }
    match (unix_host, containment, unexpected.is_empty()) {
        (Some(unix_host), Some(containment), true) => Ok((unix_host, containment)),
        _ => Err(format!(
            "editor-ndjson-process requires exactly one Unix-editor and one \
             complete-descendant-containment lease; unexpected or duplicate leases: \
             {unexpected:?}"
        )),
    }
}

fn panic_text(payload: Box<dyn std::any::Any + Send>) -> String {
    if let Some(message) = payload.downcast_ref::<&str>() {
        (*message).to_owned()
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message.clone()
    } else {
        "non-string panic payload".to_owned()
    }
}

impl ScenarioScope {
    pub fn install_editor_ndjson_process(&mut self) -> Result<(), String> {
        let (declared, clock, randomness, fixture_identity, decision) = {
            let plan = self.plan.as_ref().ok_or_else(|| {
                "editor-ndjson-process installation requires a scenario plan".to_owned()
            })?;
            (
                plan.metadata().adapters.clone(),
                plan.metadata().clock,
                plan.metadata().randomness,
                plan.optional_fixture().cloned(),
                plan.capability_decision().clone(),
            )
        };
        if !declared.contains(&ScenarioAdapter::EditorNdjsonProcess) {
            return Err(self.installed_adapters.reject(
                "adapter `editor-ndjson-process` was installed but is not declared by the \
                 reviewed scenario",
            ));
        }
        if self.editor_ndjson_process.is_some() {
            return Err(self
                .installed_adapters
                .reject("adapter `editor-ndjson-process` was installed more than once"));
        }
        let fixture_identity = fixture_identity.ok_or_else(|| {
            self.installed_adapters
                .reject("editor-ndjson-process installation requires a reviewed fixture identity")
        })?;
        let adapter = match EditorNdjsonProcessAdapter::install(
            clock,
            randomness,
            &fixture_identity,
            &decision,
            &mut self.processes,
            &mut self.cleanup_resources,
        ) {
            Ok(adapter) => adapter,
            Err(error) => {
                let error = format!("install adapter `editor-ndjson-process`: {error}");
                self.installed_adapters.reject(error.clone());
                return Err(error);
            }
        };
        self.installed_adapters
            .record(&declared, ScenarioAdapter::EditorNdjsonProcess)?;
        self.editor_ndjson_process = Some(adapter);
        Ok(())
    }

    pub fn editor_ndjson_process(&self) -> Result<&EditorNdjsonProcessAdapter, String> {
        self.editor_ndjson_process
            .as_ref()
            .ok_or_else(|| "editor-ndjson-process adapter is not installed".to_owned())
    }

    pub fn request_editor_ndjson(
        &mut self,
        request: &EditorHostRequest,
    ) -> Result<EditorHostResponse, String> {
        let adapter = self
            .editor_ndjson_process
            .as_ref()
            .ok_or_else(|| "editor-ndjson-process adapter is not installed".to_owned())?;
        adapter.request(&mut self.processes, request)
    }

    pub fn finish_editor_ndjson_process(&mut self) -> Result<(), String> {
        let adapter = self
            .editor_ndjson_process
            .as_ref()
            .ok_or_else(|| "editor-ndjson-process adapter is not installed".to_owned())?;
        adapter.finish(&mut self.processes)
    }
}

#[cfg(test)]
#[path = "../../tests/scenario/adapters/editor_ndjson_process/mod.rs"]
mod tests;
