//! The commands that take any route by name: `acacia run <ROUTE>`, `acacia list`
//! and `acacia stream`. Standard output carries what was asked for as JSON, and
//! standard error all else.

use std::{
    fs::File,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::Ordering,
};

use acacia_editor_client::block_on;
use acacia_editor_protocol::{
    agentic::{ListArguments, MAX_MESSAGE_BYTES, ObserveArguments, RunArguments},
    jobs::JobStatus,
    routes::api,
};
use acacia_launcher::store::LauncherStore;
use clap::Args;
use serde_json::{Value, json};

use crate::{error::CliError, router, routes};

/// How long one look at the events waits for news, so how late a Ctrl-C can end
/// a stream.
const LOOK_MS: u64 = 200;

/// A run of routes by name, which is all that `acacia run` does in a build
/// without the players' run.
#[derive(Debug, Args)]
#[group(id = "route_call", multiple = true, required = cfg!(not(feature = "run")))]
pub struct RouteCallArgs {
    /// Run this route, wherever its scope runs, and print its result as JSON;
    /// `acacia list` names the routes. Without one, the project's game runs.
    #[arg(value_name = "ROUTE", group = "called")]
    pub route: Option<String>,

    /// Arguments of the route, a JSON object: inline, @FILE, or - for stdin.
    #[arg(long, value_name = "JSON", requires = "route", conflicts_with = "batch")]
    pub args: Option<String>,

    /// Routes to run one after another until one fails, a JSON array of
    /// {"operation":ROUTE,"args":{...}}: inline, @FILE, or - for stdin.
    #[arg(long, value_name = "JSON", group = "called")]
    pub batch: Option<String>,

    /// Run the steps in one tick as one undo step, all of them or none. For
    /// routes of the session scope.
    #[arg(long, requires = "called")]
    pub atomic: bool,

    /// Start only if the world is at this revision, so an edit based on an old
    /// read cannot land on newer work. For routes of the session scope.
    #[arg(long, value_name = "REVISION", requires = "called")]
    pub expect_revision: Option<u64>,
}

/// Which routes to list.
#[derive(Debug, Args)]
pub struct ListArgs {
    /// List only the routes with this text in their name or description.
    pub query: Option<String>,

    /// Project whose open editor adds the routes of its session.
    #[arg(long, default_value = ".")]
    pub project: PathBuf,

    /// Show the one route that QUERY names, with the schemas of its arguments
    /// and its result.
    #[arg(long, requires = "query")]
    pub schema: bool,

    /// How many of the routes to pass over.
    #[arg(long, default_value_t = 0)]
    pub offset: usize,

    /// How many routes to list at most.
    #[arg(long)]
    pub limit: Option<usize>,
}

/// Which events to tell.
#[derive(Debug, Args)]
pub struct StreamArgs {
    /// Topic of the events, such as job.progress, or * for all.
    #[arg(default_value = "*")]
    pub topic: String,

    /// Project whose open editor tells its events.
    #[arg(long, default_value = ".")]
    pub project: PathBuf,

    /// Go on after the event that had this cursor.
    #[arg(long)]
    pub cursor: Option<String>,

    /// Tell what there is to tell at once, and end.
    #[arg(long)]
    pub once: bool,

    /// How many events to read at a time.
    #[arg(long)]
    pub limit: Option<usize>,

    /// Tell only the events of this job until it is over, and then the job.
    #[arg(long, value_name = "JOB")]
    pub job_id: Option<String>,
}

impl RouteCallArgs {
    /// Whether routes are to run, rather than the project's game.
    pub fn is_given(&self) -> bool {
        self.route.is_some() || self.batch.is_some()
    }

    fn into_run(self) -> Result<RunArguments, CliError> {
        let args = self.args.as_deref().map(read_json).transpose()?;
        let batch = self.batch.as_deref().map(read_json).transpose()?;
        Ok(RunArguments {
            operation: self.route,
            args,
            batch: batch.map(serde_json::from_value).transpose()?,
            atomic: self.atomic,
            expect_revision: self.expect_revision,
            ..Default::default()
        })
    }
}

/// Run routes by name, those of the Launcher scope on `launcher`, and print what
/// they answer with.
pub fn cmd_run_routes(launcher: &LauncherStore, project: &Path, args: RouteCallArgs) -> Result<(), CliError> {
    let run = args.into_run()?;
    let project = enter(project)?;
    let mut answer = acacia_process_supervisor::take_stdout()?;
    routes::run_all_in_foreground(Some(&project), Some(launcher), &run, run.clone())?.finish(|value| {
        writeln!(answer, "{value}")?;
        Ok(())
    })
}

/// Print one page of the routes there are.
pub fn cmd_list(args: ListArgs) -> Result<(), CliError> {
    let (query, operation) = if args.schema {
        (None, args.query)
    } else {
        (args.query, None)
    };
    let list = ListArguments {
        query,
        operation,
        schema: args.schema,
        offset: args.offset,
        limit: args.limit,
        ..Default::default()
    };
    let project = args.project;
    let listing = block_on(router::list(router::Target::of(Some(&project)), &list))??;
    if !listing.has_session && !args.schema {
        eprintln!(
            "No editor has project '{}' open, so the routes of a session are not listed. Start one with {}.",
            project.display(),
            api::LAUNCHER_EDITOR_START
        );
    }
    writeln!(io::stdout(), "{}", listing.page)?;
    Ok(())
}

/// Print each event on a line of its own as it comes, until Ctrl-C. With a job,
/// end after the job does.
pub fn cmd_stream(args: StreamArgs) -> Result<(), CliError> {
    let interrupted = routes::interruption()?;
    let mut observe = ObserveArguments {
        job_id: args.job_id,
        topic: Some(args.topic),
        cursor: args.cursor,
        limit: args.limit,
        wait_ms: Some(if args.once { 0 } else { LOOK_MS }),
    };
    let mut lines = io::stdout().lock();
    block_on(async {
        while !interrupted.load(Ordering::Acquire) {
            let page = router::observe(Some(&args.project), &observe).await?;
            if observe.cursor.is_some() && page["gap"] == true {
                eprintln!("Some events were gone before they could be told.");
            }
            for event in events_of(&page, observe.job_id.as_deref()) {
                writeln!(lines, "{event}")?;
            }
            let is_over =
                JobStatus::of_page(&page).is_some_and(|status| status.is_terminal()) && page["hasMore"] != true;
            if args.once || is_over {
                if let Some(job) = page.get("job") {
                    writeln!(lines, "{}", json!({"job":job}))?;
                }
                break;
            }
            lines.flush()?;
            observe.cursor = page["cursor"].as_str().map(str::to_owned);
        }
        lines.flush()?;
        Ok(())
    })?
}

/// The events of `page`, or those of one `job` in it, each with the cursor that
/// goes on after it.
fn events_of<'a>(page: &'a Value, job: Option<&'a str>) -> impl Iterator<Item = Value> + 'a {
    let session = page["cursor"].as_str().and_then(|cursor| cursor.rsplit_once(':'));
    page["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(move |event| job.is_none_or(|job| event["data"]["jobId"] == job))
        .map(move |event| {
            let mut event = event.clone();
            if let Some((session, _)) = session {
                event["cursor"] = json!(format!("{session}:{}", event["sequence"]));
            }
            event
        })
}

/// Work in the project folder, as the editor and its workers do, so a relative
/// path among the arguments of a route names one file wherever the route runs.
pub(crate) fn enter(project: &Path) -> Result<PathBuf, CliError> {
    let entered = project.canonicalize().and_then(|project| {
        std::env::set_current_dir(&project)?;
        Ok(project)
    });
    entered.map_err(|source| CliError::ProjectFolder {
        path: project.to_owned(),
        source,
    })
}

/// The JSON in `source`: inline, in the file after an `@`, or on standard input
/// for `-`.
fn read_json(source: &str) -> Result<Value, CliError> {
    let mut text = Vec::new();
    let mut read = |input: &mut dyn Read| input.take(MAX_MESSAGE_BYTES as u64 + 1).read_to_end(&mut text);
    if source == "-" {
        read(&mut io::stdin().lock())?;
    } else if let Some(path) = source.strip_prefix('@') {
        File::open(path)
            .and_then(|mut file| read(&mut file))
            .map_err(|source| CliError::ArgumentsFile {
                path: path.into(),
                source,
            })?;
    } else {
        return Ok(serde_json::from_str(source)?);
    }
    if text.len() > MAX_MESSAGE_BYTES {
        return Err(CliError::ArgumentsTooLarge);
    }
    Ok(serde_json::from_slice(&text)?)
}

#[cfg(test)]
#[path = "tests/route_commands/mod.rs"]
mod tests;
