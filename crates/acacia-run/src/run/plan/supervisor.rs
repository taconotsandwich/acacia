//! Runs the instances of a plan together: starts each one once what it refers
//! to is published, a native one as a process and a web one as a page in the
//! browser, shows what the processes print, and ends them all with the run.

use std::{
    io::{self, BufRead, BufReader, Read, Write},
    process::{Command, ExitStatus, Stdio},
    sync::{
        atomic::AtomicBool,
        mpsc::{Receiver, SyncSender, sync_channel},
    },
    thread,
    time::{Duration, Instant},
};

use acacia_app::engine::PublishedValue;
use acacia_project::play_plan::ReferenceSource;
use acacia_web_bundle_server::WebBundleServer;

use super::{InstanceLaunch, Published, Session, environment, is_web, missing_references, page_query, page_session};
use crate::{
    error::{InstanceExit, RunError},
    run::{CANCELLATION_POLL, RunningProcess, browser::PageOpener, check_cancellation, web::start_server},
};

/// How long the last output of an instance is waited for once its process is
/// gone. Only a descendant that left the containment holds a stream open for
/// longer.
const OUTPUT_GRACE: Duration = Duration::from_secs(1);

/// How many lines wait to be shown before the instances that print them wait
/// as well.
const LINE_QUEUE: usize = 1024;

/// Starts the program that opens the page at an address.
type OpenPage<'a> = &'a dyn Fn(&str) -> Result<PageOpener, RunError>;

/// Where the run shows what its instances print.
pub(in crate::run) struct Output<'a> {
    pub(in crate::run) stdout: &'a mut dyn Write,
    pub(in crate::run) stderr: &'a mut dyn Write,
}

impl Output<'_> {
    fn show(&mut self, stream: Stream, instance: &str, text: &str) -> io::Result<()> {
        let output = match stream {
            Stream::Stdout => &mut self.stdout,
            Stream::Stderr => &mut self.stderr,
        };
        output.write_all(format!("[{instance}] {text}\n").as_bytes())?;
        output.flush()
    }
}

#[derive(Clone, Copy)]
enum Stream {
    Stdout,
    Stderr,
}

/// What a thread that reads a stream of the instance at `index` tells the
/// supervisor.
struct StreamEvent {
    index: usize,
    stream: Stream,
    /// One line without its ending, or `None` once the stream ended.
    line: Option<String>,
}

enum State {
    Waiting,
    Running(RunningProcess),
    /// The page of a web instance was opened. Nothing tells when it is closed,
    /// so it counts as running until the run ends.
    Opened(PageOpener),
    /// The process is gone; `until` ends the wait for its last output.
    Draining {
        status: ExitStatus,
        until: Instant,
    },
    Ended(ExitStatus),
    /// The run ended it.
    Stopped,
}

struct Instance<'a> {
    launch: &'a InstanceLaunch<'a>,
    state: State,
    /// How many of its two streams are still read.
    open_streams: usize,
}

impl Instance<'_> {
    fn name(&self) -> &str {
        self.launch.instance.name()
    }

    /// The page of this instance could not be opened because of `source`.
    fn page_error(&self, source: RunError) -> RunError {
        RunError::PlanPageNotOpened {
            instance: self.name().to_owned(),
            source: Box::new(source),
        }
    }

    /// The status of an instance that ended by itself.
    fn exit(&self) -> Option<InstanceExit> {
        match self.state {
            State::Draining { status, .. } | State::Ended(status) => Some(InstanceExit {
                instance: self.name().to_owned(),
                status,
            }),
            State::Waiting | State::Running(_) | State::Opened(_) | State::Stopped => None,
        }
    }
}

struct Supervisor<'plan, 'output> {
    instances: Vec<Instance<'plan>>,
    /// Serves the pages of the web instances, if the plan has any.
    pages: Option<WebBundleServer>,
    open_page: OpenPage<'plan>,
    session: Session,
    published: Published,
    output: Output<'output>,
    /// Cloned for each reading thread; the one here keeps `events` open while
    /// no instance runs.
    sender: SyncSender<StreamEvent>,
    events: Receiver<StreamEvent>,
}

/// Run the instances until the plan ends, `smoke` is over or the run is
/// cancelled. None of the processes runs any more afterwards: a player is
/// terminated, and so is a server that does not end within `server_shutdown`
/// once asked. A page stays open in the browser, but its server is gone.
pub(in crate::run) fn supervise<'a>(
    launches: &'a [InstanceLaunch<'a>],
    open_page: OpenPage<'a>,
    smoke: Option<Duration>,
    cancellation: &AtomicBool,
    server_shutdown: Duration,
    output: Output<'_>,
) -> Result<(), RunError> {
    let pages = launches
        .iter()
        .find(|launch| is_web(launch.instance))
        .map(|launch| start_server(&launch.product, None, None))
        .transpose()?;
    let (sender, events) = sync_channel(LINE_QUEUE);
    let mut supervisor = Supervisor {
        instances: launches
            .iter()
            .map(|launch| Instance {
                launch,
                state: State::Waiting,
                open_streams: 0,
            })
            .collect(),
        session: pages.as_ref().map_or_else(Session::new, |pages| {
            page_session(format!("http://{}", pages.address()))
        }),
        pages,
        open_page,
        published: Published::new(),
        output,
        sender,
        events,
    };
    let ended = supervisor.run(smoke, cancellation);
    supervisor.stop(server_shutdown);
    ended
}

impl Supervisor<'_, '_> {
    fn run(&mut self, smoke: Option<Duration>, cancellation: &AtomicBool) -> Result<(), RunError> {
        check_cancellation(cancellation)?;
        self.announce_waiting()?;
        let smoke_end = smoke.map(|smoke| Instant::now() + smoke);
        self.start_ready()?;
        loop {
            check_cancellation(cancellation)?;
            let wait = smoke_end.map_or(CANCELLATION_POLL, |end| {
                end.saturating_duration_since(Instant::now()).min(CANCELLATION_POLL)
            });
            self.take_output(wait)?;
            self.start_ready()?;
            self.check_openers()?;
            let plan_ended = self.settle_exits()?;
            match smoke_end {
                Some(end) if plan_ended || Instant::now() >= end => return self.smoke_outcome(),
                None if plan_ended => return self.outcome(),
                _ => {}
            }
        }
    }

    fn announce_waiting(&mut self) -> io::Result<()> {
        for instance in &self.instances {
            let (missing, _) = missing_references(instance.launch.instance, &self.published, &self.session);
            let awaited: Vec<String> = missing
                .into_iter()
                .filter_map(|reference| match reference.source {
                    ReferenceSource::Instance(name) => Some(format!("'{}' of '{name}'", reference.key)),
                    ReferenceSource::Session => None,
                })
                .collect();
            if !awaited.is_empty() {
                let text = format!("waits for {}", awaited.join(", "));
                self.output.show(Stream::Stderr, instance.name(), &text)?;
            }
        }
        Ok(())
    }

    /// Start every waiting instance whose references all have a value.
    fn start_ready(&mut self) -> Result<(), RunError> {
        for (index, instance) in self.instances.iter_mut().enumerate() {
            if !matches!(instance.state, State::Waiting) {
                continue;
            }
            let resolved = instance.launch.instance;
            let Ok(values) = resolved.launch_values(&self.published, &self.session) else {
                continue;
            };
            if let Some(pages) = self.pages.as_ref().filter(|_| is_web(resolved)) {
                let address = format!("{}{}", pages.url(), page_query(resolved, values)?);
                let opener = (self.open_page)(&address).map_err(|source| instance.page_error(source))?;
                instance.state = State::Opened(opener);
                self.output
                    .show(Stream::Stderr, resolved.name(), "opened in the browser")?;
                continue;
            }
            let executable = &instance.launch.product;
            let directory = executable.parent().ok_or(RunError::PlayerMissingWorkingDir)?;
            let mut command = Command::new(executable);
            command
                .current_dir(directory)
                .envs(environment(resolved, values)?)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            let mut process = RunningProcess::spawn(&mut command).map_err(|source| RunError::PlanInstanceSpawn {
                instance: resolved.name().to_owned(),
                path: executable.clone(),
                source,
            })?;
            let stdout = process.child.stdout.take().expect("standard output is piped");
            let stderr = process.child.stderr.take().expect("standard error is piped");
            instance.state = State::Running(process);
            read_lines(stdout, index, Stream::Stdout, self.sender.clone())?;
            instance.open_streams += 1;
            read_lines(stderr, index, Stream::Stderr, self.sender.clone())?;
            instance.open_streams += 1;
        }
        Ok(())
    }

    /// Fail if a page could not be opened.
    fn check_openers(&mut self) -> Result<(), RunError> {
        for instance in &mut self.instances {
            if let State::Opened(opener) = &mut instance.state {
                opener.check().map_err(|source| instance.page_error(source))?;
            }
        }
        Ok(())
    }

    /// Show what the instances printed, after waiting for it up to `wait`.
    /// Every line that is taken is handled, whether or not one before it could
    /// be shown.
    fn take_output(&mut self, wait: Duration) -> io::Result<()> {
        let Ok(first) = self.events.recv_timeout(wait) else {
            return Ok(());
        };
        let mut events = vec![first];
        events.extend(self.events.try_iter().take(LINE_QUEUE));
        let mut shown = Ok(());
        for event in events {
            shown = shown.and(self.take_event(event));
        }
        shown
    }

    fn take_event(&mut self, event: StreamEvent) -> io::Result<()> {
        let instance = &mut self.instances[event.index];
        let Some(line) = event.line else {
            instance.open_streams -= 1;
            return Ok(());
        };
        let name = instance.name();
        if let Some(PublishedValue { key, value }) = PublishedValue::parse_line(&line) {
            self.published
                .entry(name.to_owned())
                .or_default()
                .insert(key.as_str().to_owned(), value);
            return self.output.show(event.stream, name, &format!("published {key}"));
        }
        self.output.show(event.stream, name, &line)
    }

    /// Take note of the instances that ended. Whether the plan ended with them:
    /// a page never ends, so only the native instances count.
    fn settle_exits(&mut self) -> Result<bool, RunError> {
        for index in 0..self.instances.len() {
            let instance = &mut self.instances[index];
            if let State::Running(process) = &mut instance.state
                && let Some(status) = process.exit_status()?
            {
                let until = Instant::now() + OUTPUT_GRACE;
                instance.state = State::Draining { status, until };
            }
            if let State::Draining { status, until } = instance.state
                && (instance.open_streams == 0 || Instant::now() >= until)
            {
                instance.state = State::Ended(status);
                let text = format!("ended with {status}");
                self.output.show(Stream::Stderr, instance.name(), &text)?;
                self.check_awaited(index, status)?;
            }
        }
        let ended = |instance: &&Instance| matches!(instance.state, State::Ended(_));
        let mut native = self
            .instances
            .iter()
            .filter(|instance| !is_web(instance.launch.instance))
            .peekable();
        let all_ended = native.peek().is_some() && native.all(|instance| ended(&instance));
        Ok(all_ended
            || self
                .instances
                .iter()
                .filter(ended)
                .any(|instance| instance.launch.instance.essential()))
    }

    /// Fail if an instance waits for a value that the one at `ended` did not
    /// publish.
    fn check_awaited(&self, ended: usize, status: ExitStatus) -> Result<(), RunError> {
        let ended = self.instances[ended].name();
        for waiting in &self.instances {
            if !matches!(waiting.state, State::Waiting) {
                continue;
            }
            let (missing, _) = missing_references(waiting.launch.instance, &self.published, &self.session);
            for reference in missing {
                if matches!(&reference.source, ReferenceSource::Instance(name) if name == ended) {
                    return Err(RunError::PlanValueNeverPublished {
                        exit: InstanceExit {
                            instance: ended.to_owned(),
                            status,
                        },
                        waiting: waiting.name().to_owned(),
                        key: reference.key,
                    });
                }
            }
        }
        Ok(())
    }

    fn exits(&self) -> impl Iterator<Item = InstanceExit> {
        self.instances.iter().filter_map(Instance::exit)
    }

    /// The outcome of a plan that ended.
    fn outcome(&self) -> Result<(), RunError> {
        let exits: Vec<InstanceExit> = self.exits().filter(|exit| !exit.status.success()).collect();
        if exits.is_empty() {
            Ok(())
        } else {
            Err(RunError::PlanNonZeroExits { exits })
        }
    }

    /// The outcome of a smoke run, which wants every instance to run at its end.
    fn smoke_outcome(&self) -> Result<(), RunError> {
        let exits: Vec<InstanceExit> = self.exits().collect();
        let waiting: Vec<String> = self
            .instances
            .iter()
            .filter(|instance| matches!(instance.state, State::Waiting))
            .map(|instance| instance.name().to_owned())
            .collect();
        if exits.is_empty() && waiting.is_empty() {
            Ok(())
        } else {
            Err(RunError::PlanSmokeNotRunning { waiting, exits })
        }
    }

    /// End what still runs, and show what it prints until then. Nothing here
    /// can fail the run: a server that could not be asked is terminated with
    /// those that did not heed it.
    fn stop(&mut self, server_shutdown: Duration) {
        for instance in &mut self.instances {
            match &instance.state {
                State::Running(server) if instance.launch.instance.role().is_server() => {
                    let _ = server.containment.request_stop();
                }
                State::Running(_) => instance.state = State::Stopped,
                _ => {}
            }
        }
        let shutdown_end = Instant::now() + server_shutdown;
        while self.servers_run() && Instant::now() < shutdown_end {
            let left = shutdown_end.saturating_duration_since(Instant::now());
            let _ = self.take_output(left.min(CANCELLATION_POLL));
        }
        for instance in &mut self.instances {
            if matches!(instance.state, State::Running(_)) {
                instance.state = State::Stopped;
            }
        }
        let output_end = Instant::now() + OUTPUT_GRACE;
        while self.instances.iter().any(|instance| instance.open_streams > 0) && Instant::now() < output_end {
            let left = output_end.saturating_duration_since(Instant::now());
            let _ = self.take_output(left.min(CANCELLATION_POLL));
        }
    }

    /// Whether a server that was asked to end still runs.
    fn servers_run(&mut self) -> bool {
        let mut run = false;
        for instance in &mut self.instances {
            if let State::Running(server) = &mut instance.state {
                match server.exit_status() {
                    Ok(None) => run = true,
                    Ok(Some(_)) | Err(_) => instance.state = State::Stopped,
                }
            }
        }
        run
    }
}

/// Send each line of `pipe` to the supervisor from a thread that ends with the
/// stream, or with the first line after the supervisor is gone. Nothing joins
/// it: a descendant that left the containment can hold the stream open for as
/// long as it likes.
fn read_lines(
    pipe: impl Read + Send + 'static,
    index: usize,
    stream: Stream,
    sender: SyncSender<StreamEvent>,
) -> io::Result<()> {
    thread::Builder::new()
        .name("acacia-plan-output".into())
        .spawn(move || {
            let mut pipe = BufReader::new(pipe);
            let mut line = Vec::new();
            while pipe.read_until(b'\n', &mut line).is_ok_and(|read| read > 0) {
                let text = line.strip_suffix(b"\n").unwrap_or(&line);
                let text = text.strip_suffix(b"\r").unwrap_or(text);
                let event = StreamEvent {
                    index,
                    stream,
                    line: Some(String::from_utf8_lossy(text).into_owned()),
                };
                if sender.send(event).is_err() {
                    return;
                }
                line.clear();
            }
            let _ = sender.send(StreamEvent {
                index,
                stream,
                line: None,
            });
        })
        .map(drop)
}

#[cfg(all(test, unix))]
#[path = "../../tests/plan/supervisor.rs"]
mod tests;
