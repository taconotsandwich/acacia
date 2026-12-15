use crate::error::EditorCliError as Error;
use acacia_editor_client::{HostMode, Target, resolve_target};
use acacia_editor_protocol::agentic::{
    AgenticJob, AgenticJobStatus, DEFAULT_LIST_LIMIT, DEFAULT_OBSERVE_LIMIT, DEFAULT_RUN_MAX_BYTES, ListArguments,
    MAX_MESSAGE_BYTES, ObserveArguments, RunArguments,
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
        .map_err(Error::Other)
}

async fn execute(mode: HostMode, mut options: EditorOptions) -> Result<(), String> {
    if let Operation::Run {
        operation: Some(operation),
        args,
        idle_timeout,
        ..
    } = &options.action
        && operation == "session.start"
    {
        if mode != HostMode::Headless {
            return Err("session.start belongs to editor headless".into());
        }
        if options.session.is_some() {
            return Err("Starting a new session cannot select an existing --session".into());
        }
        if args
            .as_deref()
            .map(read_json)
            .transpose()?
            .is_some_and(|value| value != json!({}))
        {
            return Err("session.start uses --project and --socket; args must be empty".into());
        }
        let project = options
            .project
            .unwrap_or(std::env::current_dir().map_err(|e| e.to_string())?);
        let idle_timeout = idle_timeout.map(Duration::from_secs);
        return lifecycle::start_session(&project, options.socket, idle_timeout).await;
    }
    if options.project.is_none() && options.socket.is_none() {
        options.project = Some(std::env::current_dir().map_err(|e| e.to_string())?);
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
        return Err("--idle-timeout is for a session this command starts: session.start or --detach".into());
    }
    let mut owned = None;
    let mut socket = options.socket;
    if mode == HostMode::Headless && !explicit {
        if matches!(&options.action, Operation::Run { operation: Some(name), .. } if name == "session.stop") {
            return Err("session.stop needs an explicit --session or --socket".into());
        }
        if let Operation::Run {
            detach: true,
            idle_timeout,
            ..
        } = &options.action
        {
            let project = options.project.as_deref().ok_or("Select a --project")?;
            let idle_timeout = idle_timeout.map(Duration::from_secs);
            socket = Some(lifecycle::session_for_detached_run(project, idle_timeout).await?);
        } else {
            let project = options.project.clone();
            let thread = tokio::task::spawn_blocking(move || crate::host::start(project.as_deref()))
                .await
                .map_err(|error| error.to_string())?
                .map_err(|error| error.to_string())?;
            let path = lifecycle::ephemeral_socket();
            let control = thread
                .handle()
                .start_control(path.clone())
                .map_err(|error| error.to_string())?;
            socket = Some(path);
            owned = Some((control, thread));
        }
    }
    let target = Target {
        mode,
        project: options.project,
        session: options.session,
    };
    let mut client = resolve_target(socket, target)
        .await
        .map_err(|error| error.to_string())?;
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
            let value = serde_json::to_value(args).map_err(|error| error.to_string())?;
            output(
                client
                    .invoke(acacia_editor_protocol::routes::api::AGENTIC_LIST, value)
                    .await
                    .map_err(|error| error.to_string())?,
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
                return Err("session.stop belongs to editor headless".into());
            }
            if stop && parsed_args.as_ref().is_some_and(|value| *value != json!({})) {
                return Err("session.stop takes no operation arguments".into());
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
                    .map(|source| serde_json::from_value(read_json(source)?).map_err(|error| error.to_string()))
                    .transpose()?,
                max_bytes: Some(max_bytes),
                atomic,
                expect_revision,
                read_only: false,
            };
            let payload = if stop {
                json!({})
            } else {
                serde_json::to_value(run_args).map_err(|error| error.to_string())?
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
                .await
                .map_err(|error| error.to_string())?;
            // jobs.cancel answers with the state of the job it stopped, which is
            // not this command's own to wait for.
            if detach || stop || !response.is_success() || operation.as_deref() == Some("jobs.cancel") {
                output(response)
            } else {
                let job: AgenticJob = serde_json::to_value(&response.value)
                    .and_then(serde_json::from_value)
                    .map_err(|error| format!("Host did not return an invocation: {error}"))?;
                // A tool that belongs to no run answers finished, under an id
                // nothing could observe.
                if job.status.is_terminal() {
                    output(response)
                } else {
                    // Print the handle to stderr before waiting so an interrupted
                    // caller can reconnect without replaying its edit.
                    eprintln!("Waiting for invocation {}", job.job_id);
                    output(
                        client
                            .wait_for_job(&job.job_id)
                            .await
                            .map_err(|error| error.to_string())?,
                    )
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
                let observe_value = serde_json::to_value(observe).map_err(|error| error.to_string())?;
                let observe_route = acacia_editor_protocol::routes::api::AGENTIC_OBSERVE;
                let response = tokio::select! {
                    result = client.invoke(observe_route, observe_value) => result.map_err(|error| error.to_string())?,
                    result = tokio::signal::ctrl_c() => { result.map_err(|error| error.to_string())?; break; }
                };
                let value = serde_json::to_value(&response.value).map_err(|error| error.to_string())?;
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
        thread.stop().map_err(|error| error.to_string())?;
    }
    result
}

fn read_json(source: &str) -> Result<Value, String> {
    let mut bytes = Vec::new();
    if source == "-" {
        std::io::stdin()
            .take(MAX_MESSAGE_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|error| error.to_string())?;
    } else if let Some(path) = source.strip_prefix('@') {
        std::fs::File::open(path)
            .map_err(|error| error.to_string())?
            .take(MAX_MESSAGE_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|error| error.to_string())?;
    } else {
        bytes.extend_from_slice(source.as_bytes());
    }
    if bytes.len() > MAX_MESSAGE_BYTES {
        return Err("Arguments exceed 16 MiB".into());
    }
    serde_json::from_slice(&bytes).map_err(|error| error.to_string())
}

fn output(response: acacia_editor_protocol::EditorHostResponse) -> Result<(), String> {
    let value = serde_json::to_value(&response.value).map_err(|error| error.to_string())?;
    let mut stdout = std::io::stdout().lock();
    writeln!(
        stdout,
        "{}",
        if response.value.is_some() {
            value
        } else {
            json!(response)
        }
    )
    .map_err(|error| error.to_string())?;
    stdout.flush().map_err(|error| error.to_string())?;
    if let Some(error) = response.error {
        return Err(error.message);
    }
    Ok(())
}
