//! Runs the instances of a plan together: starts each one once what it refers
//! to is published, a native one as a process and a web one as a page in a
//! browser, shows what they print, and ends them all with the run.

use std::{
    io::{self, BufRead, BufReader, Read, Write},
    mem,
    path::Path,
    process::{Command, ExitStatus, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, Sender, SyncSender, sync_channel},
    },
    thread,
    time::{Duration, Instant},
};

use acacia_app::engine::PublishedValue;
use acacia_project::play_plan::{InstanceView, ReferenceSource, ResolvedInstance};
use acacia_web_bundle_server::{
    HeadlessBrowser, PageConsole, PageConsoleLevel, WebBundleRoutes, WebBundleServer, WebBundleServerOptions,
};

use super::{
    INSTANCE_NAME, InstanceLaunch, Published, Session,
    companions::{Caller, CompanionEvent},
    environment, is_page_in_window, is_web, missing_references, page_query, page_session,
};
use crate::{
    error::{InstanceExit, RunError},
    run::{CANCELLATION_POLL, RunningProcess, browser::PageOpener, check_cancellation},
};

/// How long the last output of an instance is waited for once its process is
/// gone. Only a descendant that left the containment holds a stream open for
/// longer. Nothing tells which console lines of a page were its last, so the
/// wait for those of a headless browser always takes this long.
const OUTPUT_GRACE: Duration = Duration::from_secs(1);

/// How many lines wait to be shown before the instances that print them wait
/// as well.
const LINE_QUEUE: usize = 1024;

/// Starts the program that opens the page at an address.
type OpenPage<'a> = &'a dyn Fn(&str) -> Result<PageOpener, RunError>;

/// Takes each line that an instance prints, or that the run says about it.
trait ShowLine {
    fn show(&mut self, stream: Stream, instance: &str, text: &str) -> io::Result<()>;

    /// Take a launch value that an instance published. Only a caller that runs
    /// a game beside the instances has a use for it.
    fn publish(&mut self, _instance: &str, _key: &str, _value: &str) {}
}

/// Where the run shows what its instances print.
pub(in crate::run) struct Output<'a> {
    pub(in crate::run) stdout: &'a mut dyn Write,
    pub(in crate::run) stderr: &'a mut dyn Write,
}

impl ShowLine for Output<'_> {
    fn show(&mut self, stream: Stream, instance: &str, text: &str) -> io::Result<()> {
        let output = match stream {
            Stream::Stdout => &mut self.stdout,
            Stream::Stderr => &mut self.stderr,
        };
        output.write_all(format!("[{instance}] {text}\n").as_bytes())?;
        output.flush()
    }
}

/// The caller takes the lines when it wants them, so it never holds an
/// instance up. Once it is gone, nobody reads them.
impl ShowLine for Sender<CompanionEvent> {
    fn show(&mut self, _: Stream, instance: &str, text: &str) -> io::Result<()> {
        let _ = self.send(CompanionEvent::Line {
            instance: instance.to_owned(),
            text: text.to_owned(),
        });
        Ok(())
    }

    fn publish(&mut self, instance: &str, key: &str, value: &str) {
        let _ = self.send(CompanionEvent::Published {
            instance: instance.to_owned(),
            key: key.to_owned(),
            value: value.to_owned(),
        });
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
    /// The page of a web instance was opened in a window. Nothing tells when
    /// it is closed, so it counts as running until the run ends.
    Opened(PageOpener),
    /// The page of a web instance runs in a browser of its own.
    Headless(HeadlessBrowser),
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
    /// The query of the address of its page, which holds its launch values.
    query: String,
    /// Whether the run has told that it lost console lines of its page.
    lost_lines: bool,
    /// Whether its page shows why its game failed.
    failed: bool,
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
            State::Waiting | State::Running(_) | State::Opened(_) | State::Headless(_) | State::Stopped => None,
        }
    }
}

/// What the web instances of a plan share.
struct Pages {
    server: WebBundleServer,
    /// What each page writes to its console, under the name of its instance.
    console: Arc<PageConsole>,
}

impl Pages {
    /// Serve the pages of the web instances, if there are any. All of them come
    /// from one bundle.
    fn serve(launches: &[InstanceLaunch<'_>]) -> Result<Option<Self>, RunError> {
        let web = || launches.iter().filter(|launch| is_web(launch.instance));
        let Some(launch) = web().next() else {
            return Ok(None);
        };
        let names = web().map(|launch| launch.instance.name().to_owned());
        let console = Arc::new(PageConsole::new(INSTANCE_NAME, names));
        let options = WebBundleServerOptions {
            index_suffix: PageConsole::SCRIPT_TAG.to_owned(),
            routes: Some(Arc::clone(&console) as Arc<dyn WebBundleRoutes>),
            ..Default::default()
        };
        let server = WebBundleServer::start(&launch.product, options)?;
        Ok(Some(Self { server, console }))
    }
}

struct Supervisor<'plan, 'output> {
    instances: Vec<Instance<'plan>>,
    /// The instance whose game the caller runs itself, while it waits for its
    /// launch values.
    replaced: Option<&'plan ResolvedInstance>,
    pages: Option<Pages>,
    open_page: OpenPage<'plan>,
    headless_browser: Option<&'plan Path>,
    session: Session,
    published: Published,
    output: &'output mut dyn ShowLine,
    /// Cloned for each reading thread; the one here keeps `events` open while
    /// no instance runs.
    sender: SyncSender<StreamEvent>,
    events: Receiver<StreamEvent>,
}

/// Run the instances until the plan ends, `smoke` is over or the run is
/// cancelled. None of the processes runs any more afterwards: a player with a
/// window or a headless browser is terminated, and so is a server or a headless
/// player that does not end within `server_shutdown` once asked. A page in a
/// window stays open, but its server is gone.
///
/// `headless_browser` is the executable that a headless page runs in, which a
/// plan with one needs.
pub(in crate::run) fn supervise<'a>(
    launches: &'a [InstanceLaunch<'a>],
    open_page: OpenPage<'a>,
    headless_browser: Option<&'a Path>,
    smoke: Option<Duration>,
    cancellation: &AtomicBool,
    server_shutdown: Duration,
    mut output: Output<'_>,
) -> Result<(), RunError> {
    let mut supervisor = Supervisor::new(launches, None, open_page, headless_browser, &mut output)?;
    let ended = supervisor.run(smoke, cancellation);
    supervisor.stop(server_shutdown);
    ended
}

/// Run the instances beside `caller`, which runs the game of `replaced` itself
/// if there is one, until it stops them or one ends that its game needs, and
/// tell it what happens. They end as those of [`supervise`] do.
pub(super) fn accompany<'a>(
    launches: &'a [InstanceLaunch<'a>],
    replaced: Option<&'a ResolvedInstance>,
    open_page: OpenPage<'a>,
    headless_browser: Option<&'a Path>,
    server_shutdown: Duration,
    caller: &Caller,
) {
    let tell_end = |error| {
        let _ = caller.events.send(CompanionEvent::Ended(error));
    };
    let mut output = caller.events.clone();
    match Supervisor::new(launches, replaced, open_page, headless_browser, &mut output) {
        Ok(mut supervisor) => {
            if let Err(error) = supervisor.accompany(caller) {
                tell_end(error);
            }
            supervisor.stop(server_shutdown);
        }
        Err(error) => tell_end(error),
    }
}

impl<'plan, 'output> Supervisor<'plan, 'output> {
    /// A supervisor of `launches`, none of them started yet, with the server of
    /// their pages.
    fn new(
        launches: &'plan [InstanceLaunch<'plan>],
        replaced: Option<&'plan ResolvedInstance>,
        open_page: OpenPage<'plan>,
        headless_browser: Option<&'plan Path>,
        output: &'output mut dyn ShowLine,
    ) -> Result<Self, RunError> {
        let pages = Pages::serve(launches)?;
        let (sender, events) = sync_channel(LINE_QUEUE);
        Ok(Self {
            instances: launches
                .iter()
                .map(|launch| Instance {
                    launch,
                    state: State::Waiting,
                    open_streams: 0,
                    query: String::new(),
                    lost_lines: false,
                    failed: false,
                })
                .collect(),
            replaced,
            session: pages.as_ref().map_or_else(Session::new, |pages| {
                page_session(format!("http://{}", pages.server.address()))
            }),
            pages,
            open_page,
            headless_browser,
            published: Published::new(),
            output,
            sender,
            events,
        })
    }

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
            let plan_ended = self.advance(wait)?;
            match smoke_end {
                Some(end) if plan_ended || Instant::now() >= end => return self.smoke_outcome(),
                None if plan_ended => return self.outcome(),
                _ => {}
            }
        }
    }

    /// Run the instances until `caller` stops them, and hand it the launch
    /// values of the replaced one once each has a value.
    fn accompany(&mut self, caller: &Caller) -> Result<(), RunError> {
        self.announce_waiting()?;
        self.start_ready()?;
        let mut asked = false;
        while !caller.stopped.load(Ordering::Acquire) {
            asked |= caller.settle.swap(false, Ordering::AcqRel);
            self.hand_over_values(&caller.events)?;
            self.advance(CANCELLATION_POLL)?;
            self.check_needed()?;
            if asked && !self.drains() {
                asked = false;
                let _ = caller.events.send(CompanionEvent::Settled);
            }
        }
        Ok(())
    }

    /// Whether the last output of an instance that ended is still waited for.
    fn drains(&self) -> bool {
        self.instances
            .iter()
            .any(|instance| matches!(instance.state, State::Draining { .. }))
    }

    fn hand_over_values(&mut self, events: &Sender<CompanionEvent>) -> Result<(), RunError> {
        if let Some(replaced) = self.replaced
            && let Ok(values) = replaced.launch_values(&self.published, &self.session)
        {
            let environment = environment(replaced, values)?;
            self.replaced = None;
            let _ = events.send(CompanionEvent::Ready { environment });
        }
        Ok(())
    }

    /// Fail once an instance ended that the caller's game needs: one that
    /// failed, or an essential one.
    fn check_needed(&self) -> Result<(), RunError> {
        let needed = self.instances.iter().find_map(|instance| match instance.state {
            State::Ended(status) if !status.success() || instance.launch.instance.essential() => instance.exit(),
            _ => None,
        });
        needed.map_or(Ok(()), |exit| Err(RunError::PlanCompanionEnded { exit }))
    }

    /// Show what the instances print within `wait`, start those that became
    /// ready, and take note of the exits. Whether the plan ended with them.
    fn advance(&mut self, wait: Duration) -> Result<bool, RunError> {
        self.take_output(wait)?;
        self.start_ready()?;
        self.check_openers()?;
        self.settle_exits()
    }

    /// Every instance that waits for a value, the replaced one among them.
    fn waiting(&self) -> Vec<&'plan ResolvedInstance> {
        self.instances
            .iter()
            .filter(|instance| matches!(instance.state, State::Waiting))
            .map(|instance| instance.launch.instance)
            .chain(self.replaced)
            .collect()
    }

    fn announce_waiting(&mut self) -> io::Result<()> {
        for instance in self.waiting() {
            let (missing, _) = missing_references(instance, &self.published, &self.session);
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
                instance.query = page_query(resolved, values)?;
                let address = format!("{}{}", pages.server.url(), instance.query);
                let (state, opened) = match resolved.view() {
                    InstanceView::Window => ((self.open_page)(&address).map(State::Opened), "opened in the browser"),
                    InstanceView::Headless => {
                        let executable = self.headless_browser.expect("a headless page has its browser");
                        (
                            HeadlessBrowser::open(executable, &address)
                                .map(State::Headless)
                                .map_err(RunError::from),
                            "opened in a headless browser",
                        )
                    }
                };
                instance.state = state.map_err(|source| instance.page_error(source))?;
                self.output.show(Stream::Stderr, resolved.name(), opened)?;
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

    /// Show what the instances printed, after waiting up to `wait` for a
    /// process to print. Every line that is taken is handled, whether or not
    /// one before it could be shown.
    fn take_output(&mut self, wait: Duration) -> io::Result<()> {
        let mut events: Vec<StreamEvent> = self.events.recv_timeout(wait).into_iter().collect();
        events.extend(self.events.try_iter().take(LINE_QUEUE));
        let mut shown = Ok(());
        for event in events {
            shown = shown.and(match event.line {
                Some(line) => self.take_line(event.index, event.stream, &line),
                None => {
                    self.instances[event.index].open_streams -= 1;
                    Ok(())
                }
            });
        }
        shown.and(self.take_consoles())
    }

    /// Show what the pages wrote to their consoles, line by line as if a
    /// process had printed it.
    fn take_consoles(&mut self) -> io::Result<()> {
        let mut shown = Ok(());
        for index in 0..self.instances.len() {
            let Some(pages) = &self.pages else { break };
            let instance = &mut self.instances[index];
            let written = pages.console.take(instance.name());
            let first_loss = written.truncated && !mem::replace(&mut instance.lost_lines, true);
            for line in written.lines {
                let stream = match line.level {
                    PageConsoleLevel::Info => Stream::Stdout,
                    PageConsoleLevel::Warning | PageConsoleLevel::Error | PageConsoleLevel::Failure => Stream::Stderr,
                };
                self.instances[index].failed |= line.level == PageConsoleLevel::Failure;
                // A stack trace names the address of the page for a script in
                // the page itself.
                let message = line.message.replace(&self.instances[index].query, "");
                for text in message.split('\n') {
                    let text = text.strip_suffix('\r').unwrap_or(text);
                    shown = shown.and(self.take_line(index, stream, text));
                }
            }
            if first_loss {
                let text = "wrote to its console faster than it could be shown; some lines are missing";
                shown = shown.and(self.output.show(Stream::Stderr, self.instances[index].name(), text));
            }
        }
        shown
    }

    /// Show a line of the instance at `index`, or keep the value it publishes
    /// and show its key.
    fn take_line(&mut self, index: usize, stream: Stream, line: &str) -> io::Result<()> {
        let name = self.instances[index].name();
        if let Some(PublishedValue { key, value }) = PublishedValue::parse_line(line) {
            self.output.publish(name, key.as_str(), &value);
            self.published
                .entry(name.to_owned())
                .or_default()
                .insert(key.as_str().to_owned(), value);
            return self.output.show(stream, name, &format!("published {key}"));
        }
        self.output.show(stream, name, line)
    }

    /// Take note of the instances that ended. Whether the plan ended with them:
    /// a page in a window never ends, so only the others count.
    fn settle_exits(&mut self) -> Result<bool, RunError> {
        for index in 0..self.instances.len() {
            let instance = &mut self.instances[index];
            let exited = match &mut instance.state {
                State::Running(process) => process.exit_status()?,
                State::Headless(browser) => browser.exit_status()?,
                _ => None,
            };
            if let Some(status) = exited {
                let until = Instant::now() + OUTPUT_GRACE;
                instance.state = State::Draining { status, until };
            }
            let streams_ended = !is_web(instance.launch.instance) && instance.open_streams == 0;
            if let State::Draining { status, until } = instance.state
                && (streams_ended || Instant::now() >= until)
            {
                instance.state = State::Ended(status);
                let text = format!("ended with {status}");
                self.output.show(Stream::Stderr, instance.name(), &text)?;
                self.check_awaited(index, status)?;
            }
        }
        let ended = |instance: &&Instance| matches!(instance.state, State::Ended(_));
        let mut ending = self
            .instances
            .iter()
            .filter(|instance| !is_page_in_window(instance.launch.instance))
            .peekable();
        let all_ended = ending.peek().is_some() && ending.all(|instance| ended(&instance));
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
        for waiting in self.waiting() {
            let (missing, _) = missing_references(waiting, &self.published, &self.session);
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
    /// A page stays when its game fails, so what it shows tells of that.
    fn smoke_outcome(&self) -> Result<(), RunError> {
        let exits: Vec<InstanceExit> = self.exits().collect();
        let waiting: Vec<String> = self
            .waiting()
            .iter()
            .map(|instance| instance.name().to_owned())
            .collect();
        let failed: Vec<String> = self
            .instances
            .iter()
            .filter(|instance| instance.failed)
            .map(|instance| instance.name().to_owned())
            .collect();
        if exits.is_empty() && waiting.is_empty() && failed.is_empty() {
            Ok(())
        } else {
            Err(RunError::PlanSmokeNotRunning { waiting, failed, exits })
        }
    }

    /// End what still runs, and show what it prints until then. Nothing here
    /// can fail the run: a process that could not be asked is terminated with
    /// those that did not heed it.
    fn stop(&mut self, server_shutdown: Duration) {
        for instance in &mut self.instances {
            match &instance.state {
                // Both a server and a player without a window: neither has one
                // to close, and both end in order on the request.
                State::Running(server) if instance.launch.instance.view() == InstanceView::Headless => {
                    let _ = server.containment.request_stop();
                }
                State::Running(_) | State::Headless(_) => instance.state = State::Stopped,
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
        // No page writes any more once its server is gone.
        if let Some(pages) = &mut self.pages {
            pages.server.stop();
        }
        let _ = self.take_consoles();
    }

    /// Whether a server or a headless player that was asked to end still runs.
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
