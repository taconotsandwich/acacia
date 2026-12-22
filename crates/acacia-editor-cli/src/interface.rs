use crate::error::EditorCliError as Error;
use acacia_editor_client::resolve_target;
use acacia_editor_protocol::{
    agentic::{
        Caller, DEFAULT_LIST_LIMIT, DEFAULT_OBSERVE_LIMIT, DEFAULT_RUN_MAX_BYTES, ListArguments, MAX_MESSAGE_BYTES,
        ObserveArguments, RunArguments, SessionRegistration,
    },
    editor_lock::HostMode,
    jobs::{Job, JobStatus},
    routes::api::{EDITOR_SESSION_JOBS_CANCEL, EDITOR_SESSION_STATUS},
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
    /// Control the editor that has the project open, including unsaved state.
    Live(EditorOptions),
    /// Control that editor, or author without a window when there is none.
    Headless(EditorOptions),
}

#[derive(Args)]
pub struct EditorOptions {
    #[arg(long, global = true)]
    project: Option<PathBuf>,
    #[arg(long, global = true)]
    socket: Option<PathBuf>,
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
        #[arg(long, help = format!(
            "Start only if the world is at this revision, which {EDITOR_SESSION_STATUS} reports, so an edit \
             based on an old read cannot land on newer work"
        ))]
        expect_revision: Option<u64>,
        /// Return the job ID immediately. In headless mode, when no editor has
        /// the project open, the work goes to a new session that stops itself
        /// once it has nothing to do.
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
    let (headless, options) = match action {
        EditorAction::Live(options) => (false, options),
        EditorAction::Headless(options) => (true, options),
    };
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(execute(headless, options))
}

/// Carry out `options`, starting a session for them when no editor has the
/// project open and the command is a `headless` one.
async fn execute(headless: bool, mut options: EditorOptions) -> Result<(), Error> {
    if let Operation::Run {
        operation: Some(operation),
        args,
        idle_timeout,
        ..
    } = &options.action
        && operation == "session.start"
    {
        if !headless {
            return Err(Error::InvalidUsage("session.start belongs to editor headless"));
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
    let stops = matches!(&options.action, Operation::Run { operation: Some(name), .. } if name == "session.stop");
    if headless
        && !stops
        && socket.is_none()
        && let Some(project) = &options.project
    {
        if let Operation::Run {
            detach: true,
            idle_timeout,
            ..
        } = &options.action
        {
            let idle_timeout = idle_timeout.map(Duration::from_secs);
            socket = Some(lifecycle::session_for_detached_run(project, idle_timeout).await?);
        } else if let Some(open) = lifecycle::socket_of_open_editor(project).await? {
            socket = Some(open);
        } else {
            let project = project.clone();
            let thread = tokio::task::spawn_blocking(move || crate::host::start(Some(&project))).await??;
            let path = lifecycle::ephemeral_socket();
            let control = thread.handle().start_control(path.clone())?;
            socket = Some(path);
            owned = Some((control, thread));
        }
    }
    let mut client = resolve_target(socket, options.project)?;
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
                caller: Caller::Client,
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
            if stops && !headless {
                return Err(Error::InvalidUsage("session.stop belongs to editor headless"));
            }
            if stops && parsed_args.as_ref().is_some_and(|value| *value != json!({})) {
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
                caller: Caller::Client,
            };
            let payload = if stops {
                json!({})
            } else {
                serde_json::to_value(run_args)?
            };
            let stopping: Option<SessionRegistration> = if stops {
                let session = client
                    .invoke(acacia_editor_protocol::routes::api::AGENTIC_SESSION, json!({}))
                    .await?;
                let session: SessionRegistration =
                    serde_json::to_value(&session.value).and_then(serde_json::from_value)?;
                if session.mode != HostMode::Headless.as_str() {
                    return Err(Error::InvalidUsage(
                        "session.stop stops a headless session; close a windowed editor in its window",
                    ));
                }
                Some(session)
            } else {
                None
            };
            let response = client
                .invoke(
                    if stops {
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
            // Cancelling answers with the state of the job it stopped, which is
            // not this command's own to wait for.
            if detach || stops || !response.is_success() || operation.as_deref() == Some(EDITOR_SESSION_JOBS_CANCEL) {
                output(response)
            } else {
                let job: Job = serde_json::to_value(&response.value)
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
                    output(client.wait_for_job(job.job_id.as_str()).await?)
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
                if once || JobStatus::of_page(&value).is_some_and(|status| status.is_terminal()) {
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
