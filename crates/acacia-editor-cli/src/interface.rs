use crate::error::EditorCliError as Error;
use acacia_editor_client::{Target, resolve_target};
use acacia_editor_protocol::{
    agentic::{
        AgenticJob, AgenticJobStatus, DEFAULT_LIST_LIMIT, DEFAULT_OBSERVE_LIMIT, DEFAULT_RUN_MAX_BYTES, ListArguments,
        MAX_MESSAGE_BYTES, ObserveArguments, RunArguments, SessionRegistration,
    },
    editor_lock::HostMode,
};
use clap::{Args, Subcommand};
use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    path::PathBuf,
    time::Duration,
};

mod lifecycle;

#[derive(Subcommand)]
pub enum EditorAction {
    /// Control an existing windowed editor, including unsaved state.
    Live(EditorOptions),
    /// Author without a window, in a fresh or explicitly selected session.
    Headless(EditorOptions),
}

#[derive(Args)]
pub struct EditorOptions {
    #[arg(long, global = true)]
    project: Option<PathBuf>,
    #[arg(long, global = true)]
    socket: Option<PathBuf>,
    #[arg(long, global = true)]
    session: Option<String>,
    #[command(subcommand)]
    action: Operation,
}

#[derive(Subcommand)]
enum Operation {
    /// Search loaded operations; add --schema to describe one operation.
    List {
        query: Option<String>,
        #[arg(long)]
        schema: bool,
        #[arg(long, default_value_t = 0)]
        offset: usize,
        #[arg(long, default_value_t = DEFAULT_LIST_LIMIT)]
        limit: usize,
    },
    /// Invoke an operation or a sequential batch, stopping at the first error,
    /// which also takes back the earlier steps with --atomic.
    /// Use session.start and session.stop to manage persistent headless sessions.
    Run {
        #[arg(required_unless_present = "batch", conflicts_with = "batch")]
        operation: Option<String>,
        #[arg(long, conflicts_with = "batch")]
        args: Option<String>,
        #[arg(long)]
        batch: Option<String>,
        #[arg(long, default_value_t = DEFAULT_RUN_MAX_BYTES)]
        max_bytes: usize,
        /// Run the steps in one tick as one undo step, all of them or none.
        #[arg(long)]
        atomic: bool,
        /// Start only if the world is at this revision, which session.status
        /// reports, so an edit based on an old read cannot land on newer work.
        #[arg(long)]
        expect_revision: Option<u64>,
        /// Return the job ID immediately. In headless mode with no --session or
        /// --socket, the work goes to the project's running session, or to a new
        /// one that stops itself once it has nothing to do.
        #[arg(long)]
        detach: bool,
        /// Seconds a session started by this command keeps running with nothing
        /// to do. Defaults to 900 with --detach; session.start otherwise runs
        /// until session.stop.
        #[arg(long)]
        idle_timeout: Option<u64>,
    },
    /// Stream bounded event pages as NDJSON; cursors report missed events.
    Stream {
        topic: String,
        #[arg(long)]
        cursor: Option<String>,
        #[arg(long)]
        once: bool,
        #[arg(long, default_value_t = DEFAULT_OBSERVE_LIMIT)]
        limit: usize,
        /// Include the retained status and result of this invocation.
        #[arg(long)]
        job_id: Option<String>,
    },
}

pub fn cmd_editor(action: EditorAction) -> Result<(), Error> {
    crate::initialize_editor_registry();
    let (mode, options) = match action {
        EditorAction::Live(options) => (HostMode::Live, options),
        EditorAction::Headless(options) => (HostMode::Headless, options),
    };
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(execute(mode, options))
}

async fn execute(mode: HostMode, mut options: EditorOptions) -> Result<(), Error> {
    if let Operation::Run {
        operation: Some(operation),
        args,
        idle_timeout,
        ..
    } = &options.action
        && operation == "session.start"
    {
        if mode != HostMode::Headless {
            return Err(Error::InvalidUsage("session.start belongs to editor headless"));
        }
        if options.session.is_some() {
            return Err(Error::InvalidUsage(
                "Starting a new session cannot select an existing --session",
            ));
        }
        if args
            .as_deref()
            .map(read_json)
            .transpose()?
            .is_some_and(|value| value != json!({}))
        {
            return Err(Error::InvalidUsage(
                "session.start uses --project and --socket; args must be empty",
            ));
        }
        let project = match options.project {
            Some(project) => project,
            None => std::env::current_dir()?,
        };
        let idle_timeout = idle_timeout.map(Duration::from_secs);
        return lifecycle::start_session(&project, options.socket, idle_timeout).await;
    }
    if options.project.is_none() && options.socket.is_none() {
        options.project = Some(std::env::current_dir()?);
    }
    let explicit = options.socket.is_some() || options.session.is_some();
    if matches!(
        options.action,
        Operation::Run {
            detach: false,
            idle_timeout: Some(_),
            ..
        }
    ) {
        return Err(Error::InvalidUsage(
            "--idle-timeout is for a session this command starts: session.start or --detach",
        ));
    }
    let mut owned = None;
    let mut socket = options.socket;
    if mode == HostMode::Headless && !explicit {
        if matches!(&options.action, Operation::Run { operation: Some(name), .. } if name == "session.stop") {
            return Err(Error::InvalidUsage(
                "session.stop needs an explicit --session or --socket",
            ));
        }
        if let Operation::Run {
            detach: true,
            idle_timeout,
            ..
        } = &options.action
        {
            let project = options
                .project
                .as_deref()
                .ok_or(Error::InvalidUsage("Select a --project"))?;
            let idle_timeout = idle_timeout.map(Duration::from_secs);
            socket = Some(lifecycle::session_for_detached_run(project, idle_timeout).await?);
        } else {
            let project = options.project.clone();
            let thread = tokio::task::spawn_blocking(move || crate::host::start(project.as_deref())).await??;
            let path = lifecycle::ephemeral_socket();
            let control = thread.handle().start_control(path.clone())?;
            socket = Some(path);
            owned = Some((control, thread));
        }
    }
    let target = Target {
        mode,
        project: options.project,
        session: options.session,
    };
    let mut client = resolve_target(socket, target)?;
    let result = match options.action {
        Operation::List {
            query,
            schema,
            offset,
            limit,
        } => {
            let args = ListArguments {
                query: (!schema).then_some(query.clone()).flatten(),
                operation: schema.then_some(query).flatten(),
                schema,
                offset,
                limit: Some(limit),
            };
            let value = serde_json::to_value(args)?;
            output(
                client
                    .invoke(acacia_editor_protocol::routes::api::AGENTIC_LIST, value)
                    .await?,
            )
        }
        Operation::Run {
            operation,
            args,
            batch,
            max_bytes,
            atomic,
            expect_revision,
            detach,
            idle_timeout: _,
        } => {
            let parsed_args = args.as_deref().map(read_json).transpose()?;
            let stop = operation.as_deref() == Some("session.stop");
            if stop && mode != HostMode::Headless {
                return Err(Error::InvalidUsage("session.stop belongs to editor headless"));
            }
            if stop && parsed_args.as_ref().is_some_and(|value| *value != json!({})) {
                return Err(Error::InvalidUsage("session.stop takes no operation arguments"));
            }
            let run_args = RunArguments {
                operation: if batch.is_none() { operation.clone() } else { None },
                args: if batch.is_none() {
                    Some(parsed_args.unwrap_or_else(|| json!({})))
                } else {
                    None
                },
                batch: batch
                    .as_deref()
                    .map(|source| Ok::<_, Error>(serde_json::from_value(read_json(source)?)?))
                    .transpose()?,
                max_bytes: Some(max_bytes),
                atomic,
                expect_revision,
                read_only: false,
            };
            let payload = if stop {
                json!({})
            } else {
                serde_json::to_value(run_args)?
            };
            let stopping: Option<SessionRegistration> = if stop {
                let session = client
                    .invoke(acacia_editor_protocol::routes::api::AGENTIC_SESSION, json!({}))
                    .await?;
                Some(serde_json::to_value(&session.value).and_then(serde_json::from_value)?)
            } else {
                None
            };
            let response = client
                .invoke(
                    if stop {
                        acacia_editor_protocol::routes::api::AGENTIC_STOP
                    } else {
                        acacia_editor_protocol::routes::api::AGENTIC_RUN
                    },
                    payload,
                )
                .await?;
            if response.is_success()
                && let Some(SessionRegistration {
                    pid: Some(pid),
                    project: Some(project),
                    ..
                }) = stopping
            {
                lifecycle::wait_until_closed(&project, pid).await?;
            }
            // jobs.cancel answers with the state of the job it stopped, which is
            // not this command's own to wait for.
            if detach || stop || !response.is_success() || operation.as_deref() == Some("jobs.cancel") {
                output(response)
            } else {
                let job: AgenticJob = serde_json::to_value(&response.value)
                    .and_then(serde_json::from_value)
                    .map_err(Error::InvalidInvocationResponse)?;
                // A tool that belongs to no run answers finished, under an id
                // nothing could observe.
                if job.status.is_terminal() {
                    output(response)
                } else {
                    // Print the handle to stderr before waiting so an interrupted
                    // caller can reconnect without replaying its edit.
                    eprintln!("Waiting for invocation {}", job.job_id);
                    output(client.wait_for_job(&job.job_id).await?)
                }
            }
        }
        Operation::Stream {
            topic,
            mut cursor,
            once,
            limit,
            job_id,
        } => {
            loop {
                let observe = ObserveArguments {
                    job_id: job_id.clone(),
                    topic: Some(topic.clone()),
                    cursor: cursor.clone(),
                    limit: Some(limit),
                    wait_ms: Some(if once { 0 } else { 1000 }),
                };
                let observe_value = serde_json::to_value(observe)?;
                let observe_route = acacia_editor_protocol::routes::api::AGENTIC_OBSERVE;
                let response = tokio::select! {
                    result = client.invoke(observe_route, observe_value) => result?,
                    result = tokio::signal::ctrl_c() => { result?; break; }
                };
                let value = serde_json::to_value(&response.value)?;
                cursor = value["cursor"].as_str().map(str::to_owned);
                output(response)?;
                if once || AgenticJobStatus::of_page(&value).is_some_and(|status| status.is_terminal()) {
                    break;
                }
            }
            Ok(())
        }
    };
    drop(client);
    if let Some((control, thread)) = owned {
        drop(control);
        thread.stop().map_err(Error::StopSession)?;
    }
    result
}

fn read_json(source: &str) -> Result<Value, Error> {
    let mut bytes = Vec::new();
    if source == "-" {
        std::io::stdin()
            .take(MAX_MESSAGE_BYTES as u64 + 1)
            .read_to_end(&mut bytes)?;
    } else if let Some(path) = source.strip_prefix('@') {
        std::fs::File::open(path)?
            .take(MAX_MESSAGE_BYTES as u64 + 1)
            .read_to_end(&mut bytes)?;
    } else {
        bytes.extend_from_slice(source.as_bytes());
    }
    if bytes.len() > MAX_MESSAGE_BYTES {
        return Err(Error::ArgumentsTooLarge);
    }
    Ok(serde_json::from_slice(&bytes)?)
}

fn output(response: acacia_editor_protocol::EditorHostResponse) -> Result<(), Error> {
    let value = serde_json::to_value(&response.value)?;
    let mut stdout = std::io::stdout().lock();
    writeln!(
        stdout,
        "{}",
        if response.value.is_some() {
            value
        } else {
            json!(response)
        }
    )?;
    stdout.flush()?;
    if let Some(error) = response.error {
        return Err(Error::RouteRejected(error.message));
    }
    Ok(())
}
