//! Where a run of routes goes. A Launcher route runs in this process, but for
//! `Acacia.Launcher.Focus`, which the open launcher app answers. A Project route
//! runs in the editor that has the project open, and in this process when no
//! editor has. Every other route acts on a live session, so an editor runs it.
//!
//! A worker of an editor asks nothing here: the work it was started for is its own.

use std::{
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

use acacia_editor_client::{EditorClient, EditorClientError, ObserveWait, ask_open_editor};
use acacia_editor_protocol::{
    EditorHostResponse,
    agentic::{Access, ObserveArguments, RunArguments, refusal_of, response, route_descriptor},
    editor_lock::find_editor,
    jobs::{Job, JobStore},
    routes::{LauncherRoute, Route, api, closest_routes_hint, route_spec},
};
use acacia_launcher::instance::LauncherInstancePaths;
use acacia_scripting_tools::{RouteError, RouteScope};
use serde_json::{Value, json};

use crate::{error::CliError, routes};
pub use listing::list;

mod listing;

/// How long one look at a job elsewhere waits for news of it, so how late a
/// Ctrl-C can reach that job.
const LOOK_MS: u64 = 200;

/// How long the record of a job may take to end once the editor that ran it
/// went away.
const RECORD_WAIT: Duration = Duration::from_secs(5);

const RECORD_POLL: Duration = Duration::from_millis(50);

/// What calls are about, and so who may answer them.
#[derive(Clone, Copy)]
pub struct Target<'a> {
    pub project: Option<&'a Path>,
    /// The one editor to ask, whichever has the project open.
    pub editor: Option<&'a EditorClient>,
}

impl<'a> Target<'a> {
    /// Calls on `project`, whose open editor is looked for with each.
    pub fn of(project: Option<&'a Path>) -> Self {
        Self { project, editor: None }
    }

    /// The editor's answer to the verb `api`, with the connection that brought
    /// it, or `None` when there is no editor to ask.
    async fn ask_editor(
        self,
        api: &str,
        arguments: Value,
    ) -> Result<Option<(EditorClient, EditorHostResponse)>, EditorClientError> {
        match self {
            Self {
                editor: Some(editor), ..
            } => {
                let mut editor = editor.fork();
                let response = editor.invoke(api, arguments).await?;
                Ok(Some((editor, response)))
            }
            Self {
                project: Some(project), ..
            } => ask_open_editor(project, api, arguments).await,
            _ => Ok(None),
        }
    }

    fn has_editor(self) -> Result<bool, CliError> {
        Ok(self.editor.is_some() || self.project.map(find_editor).transpose()?.flatten().is_some())
    }
}

/// Who runs an operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    /// This process, whatever is open.
    Here,
    /// The launcher app that is open.
    LauncherApp,
    /// The editor that has the project open, else this process.
    Project,
    /// The editor that has the project open.
    Editor,
}

impl Place {
    fn of(operation: &str) -> Self {
        // Only an open editor can have loaded what the registry does not know.
        let Some(spec) = route_spec(operation) else {
            return Self::Editor;
        };
        match (spec.route, spec.scope) {
            (Route::Launcher(LauncherRoute::LauncherFocus), _) => Self::LauncherApp,
            (_, RouteScope::Launcher) => Self::Here,
            (_, RouteScope::Project) => Self::Project,
            (_, RouteScope::Session | RouteScope::Window) => Self::Editor,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Here => "the calling process",
            Self::LauncherApp => "the launcher app",
            Self::Project | Self::Editor => "the editor that has the project open",
        }
    }
}

/// Where a whole run goes.
#[derive(Debug, PartialEq)]
pub struct Destination {
    place: Place,
    /// Why no editor may run it, when it has one place only while no editor has
    /// the project open.
    not_in_editor: Option<RouteError>,
}

/// Where `run` goes, or why it goes nowhere.
pub fn destination(run: &RunArguments) -> Result<Destination, RouteError> {
    routes::load_registry();
    let calls = run.clone().calls()?;
    let access = Access::of(run);
    for operation in calls.iter().map(|call| call.operation.as_str()) {
        let Some(spec) = route_spec(operation) else {
            continue;
        };
        if let Some(refusal) = access.refusal(&route_descriptor(spec)) {
            return Err(refusal);
        }
        session_guard(run, operation, spec.scope)?;
    }
    let first_in = |place| {
        calls
            .iter()
            .map(|call| call.operation.as_str())
            .find(|operation| Place::of(operation) == place)
            .map(|operation| (place, operation))
    };
    let project = first_in(Place::Project);
    let hosts: Vec<_> = [Place::Here, Place::LauncherApp, Place::Editor]
        .into_iter()
        .filter_map(first_in)
        .collect();
    let mut not_in_editor = None;
    let place = match (&hosts[..], project) {
        ([], _) => Place::Project,
        ([(place, _)], None) | ([(place @ Place::Editor, _)], Some(_)) => *place,
        ([host @ (Place::Here, _)], Some(project)) => {
            not_in_editor = Some(two_places(*host, project));
            Place::Project
        }
        ([host], Some(project)) => return Err(two_places(*host, project)),
        ([first, second, ..], _) => return Err(two_places(*first, *second)),
    };
    Ok(Destination { place, not_in_editor })
}

fn two_places((place, operation): (Place, &str), (other_place, other): (Place, &str)) -> RouteError {
    RouteError::new(
        "wrong_scope",
        format!(
            "A batch runs in one place, and '{operation}' runs in {} but '{other}' in {}; send them apart",
            place.name(),
            other_place.name()
        ),
    )
}

/// Only a live session has a world to take steps back in and to number the
/// revisions of.
fn session_guard(run: &RunArguments, operation: &str, scope: RouteScope) -> Result<(), RouteError> {
    if scope == RouteScope::Session {
        return Ok(());
    }
    let scope = scope.as_str();
    if run.atomic {
        return Err(RouteError::new(
            "not_atomic",
            format!("'{operation}' has the {scope} scope; atomic takes back steps of the session scope only"),
        ));
    }
    if run.expect_revision.is_some() {
        return Err(RouteError::new(
            "invalid_arguments",
            format!("'{operation}' has the {scope} scope; expectRevision is for steps of the session scope only"),
        ));
    }
    Ok(())
}

/// What became of a run.
pub enum Sent {
    /// This process is to run it.
    Here,
    /// Another process answered, over a connection that also reaches its job.
    Answered(Box<EditorClient>, EditorHostResponse),
}

/// Send `run` to its `destination`, unless that is this process.
pub async fn send(target: Target<'_>, run: &RunArguments, destination: Destination) -> Result<Sent, CliError> {
    if let Some(refusal) = destination.not_in_editor {
        return if target.has_editor()? {
            Err(refusal.into())
        } else {
            Ok(Sent::Here)
        };
    }
    let arguments = serde_json::to_value(run)?;
    match destination.place {
        Place::Here => Ok(Sent::Here),
        Place::LauncherApp => {
            let mut app = EditorClient::new(LauncherInstancePaths::default_socket());
            match app.invoke(api::AGENTIC_RUN, arguments).await {
                Ok(response) => Ok(Sent::Answered(Box::new(app), response)),
                Err(EditorClientError::Connect { .. }) => Err(RouteError::new(
                    "wrong_scope",
                    format!(
                        "'{}' is answered by the launcher app, and none is open",
                        api::LAUNCHER_FOCUS
                    ),
                )
                .into()),
                Err(error) => Err(error.into()),
            }
        }
        place @ (Place::Project | Place::Editor) => match target.ask_editor(api::AGENTIC_RUN, arguments).await? {
            Some((editor, response)) => Ok(Sent::Answered(Box::new(editor), response)),
            None if place == Place::Project => Ok(Sent::Here),
            None => Err(no_editor(target.project, run).into()),
        },
    }
}

/// Why nothing runs `run`, which needs an editor and finds none.
fn no_editor(project: Option<&Path>, run: &RunArguments) -> RouteError {
    let batch = run.batch.iter().flatten().map(|call| call.operation.as_str());
    let operation = run
        .operation
        .as_deref()
        .into_iter()
        .chain(batch)
        .find(|operation| Place::of(operation) == Place::Editor)
        .unwrap_or_default();
    no_editor_for(project, operation)
}

fn no_editor_for(project: Option<&Path>, operation: &str) -> RouteError {
    let nobody = nobody(project);
    let start = how_to_start();
    match route_spec(operation) {
        Some(spec) => RouteError::new(
            "wrong_scope",
            format!(
                "'{operation}' has the {} scope, which an editor serves, and {nobody}. {start}.",
                spec.scope.as_str()
            ),
        ),
        None => RouteError::new(
            "missing_tool",
            format!(
                "No route is named '{operation}', and {nobody} whose extensions could have added it. {start}.{}",
                closest_routes_hint(operation)
            ),
        ),
    }
}

fn nobody(project: Option<&Path>) -> String {
    match project {
        Some(project) => format!("no editor has project '{}' open", project.display()),
        None => "no project was given".to_owned(),
    }
}

fn how_to_start() -> String {
    format!("Start one with {}", api::LAUNCHER_EDITOR_START)
}

/// One look at the events of the editor that has `project` open and at the job
/// `args` name, waiting for news as long as they ask. A job is read from its
/// record when no editor is there to ask.
pub async fn observe(project: Option<&Path>, args: &ObserveArguments) -> Result<Value, CliError> {
    if let Some(response) = observe_in_editor(Target::of(project), args).await? {
        return answer_of(response);
    }
    let Some(id) = &args.job_id else {
        return Err(RouteError::new(
            "wrong_scope",
            format!(
                "An editor tells the events of its session, and {}. {}.",
                nobody(project),
                how_to_start()
            ),
        )
        .into());
    };
    observe_here(args, |args| {
        let job = project
            .and_then(|project| JobStore::read(project, id))
            .ok_or_else(|| RouteError::new("missing_job", "The project keeps no record of that job"))?;
        Ok(json!({"events":[],"cursor":args.cursor,"gap":false,"hasMore":false,"job":job}))
    })
    .await
}

/// The editor's answer to `args`, or `None` when there is no editor to ask.
pub async fn observe_in_editor(
    target: Target<'_>,
    args: &ObserveArguments,
) -> Result<Option<EditorHostResponse>, CliError> {
    let answered = target
        .ask_editor(api::AGENTIC_OBSERVE, serde_json::to_value(args)?)
        .await?;
    Ok(answered.map(|(_, response)| response))
}

/// The page `look` finds for `args`, waiting for news as long as they ask.
pub async fn observe_here(
    args: &ObserveArguments,
    look: impl Fn(&ObserveArguments) -> Result<Value, RouteError>,
) -> Result<Value, CliError> {
    args.bounded_limit()?;
    let mut args = args.clone();
    let wait = ObserveWait::take_from(&mut args)?;
    loop {
        let page = response(Ok(look(&args)?));
        if wait.ends_with(&mut args, &page).await? {
            return answer_of(page);
        }
    }
}

/// Have the process `run` belongs to do it, and follow its job to the end, which
/// setting `cancellation` asks for early. `None` when this process is to run it.
pub fn run_elsewhere(
    project: Option<&Path>,
    run: &RunArguments,
    cancellation: &AtomicBool,
) -> Result<Option<Job>, CliError> {
    acacia_editor_client::block_on(async {
        match send(Target::of(project), run, destination(run)?).await? {
            Sent::Here => Ok(None),
            Sent::Answered(host, response) => {
                let job: Job = serde_json::from_value(answer_of(response)?)?;
                // The answer to a cancel is the job it stopped, not one of its own.
                if cancelled_by(run) == Some(job.job_id.as_str()) {
                    return Ok(Some(Job::already_over(api::EDITOR_SESSION_JOBS_CANCEL, json!(job))));
                }
                follow(host, job, project, cancellation).await.map(Some)
            }
        }
    })?
}

/// The job `run` cancels, when that is what it does.
pub fn cancelled_by(run: &RunArguments) -> Option<&str> {
    run.operation
        .as_deref()
        .filter(|operation| *operation == api::EDITOR_SESSION_JOBS_CANCEL)?;
    run.args.as_ref()?["jobId"].as_str()
}

/// Tell the progress of the `job` that `host` runs on standard error, and answer
/// the job with the whole of its result once it is over.
async fn follow(
    mut host: Box<EditorClient>,
    mut job: Job,
    project: Option<&Path>,
    cancellation: &AtomicBool,
) -> Result<Job, CliError> {
    let id = job.job_id.clone();
    if !job.status.is_terminal() {
        eprintln!("The open editor runs this as job {id}");
    }
    let mut cancelled = false;
    let mut cursor = Value::Null;
    while !job.status.is_terminal() {
        let look = async {
            if !cancelled && cancellation.load(Ordering::Acquire) {
                let cancel = json!({"operation":api::EDITOR_SESSION_JOBS_CANCEL,"args":{"jobId":id}});
                host.invoke(api::AGENTIC_RUN, cancel).await?;
                cancelled = true;
            }
            let look = json!({"jobId":id,"topic":"job.progress","cursor":cursor,"waitMs":LOOK_MS});
            host.invoke(api::AGENTIC_OBSERVE, look).await
        };
        let mut page = match look.await {
            Ok(response) => answer_of(response)?,
            // An editor that closes ends its jobs, and their records tell how.
            Err(error) => match project.and_then(|project| ended_in_record(project, id.as_str())) {
                Some(ended) => {
                    job = ended;
                    break;
                }
                None => return Err(error.into()),
            },
        };
        for event in page["events"].as_array().into_iter().flatten() {
            if event["data"]["jobId"] == id.as_str()
                && let Some(message) = event["data"]["message"].as_str()
            {
                eprintln!("{message}");
            }
        }
        cursor = page["cursor"].take();
        job = serde_json::from_value(page["job"].take())?;
    }
    if let Some(result) = &mut job.result
        && result["truncated"] == true
        && let Some(mut whole) = project.and_then(|project| JobStore::result(project, id.as_str()))
    {
        // What is kept whole is the text, which refers to the images beside it.
        if let Some(images) = result.get_mut("images") {
            whole["images"] = images.take();
        }
        *result = whole;
    }
    Ok(job)
}

/// The value of an answer, or the refusal it is. An answered job that failed is
/// a value.
fn answer_of(response: EditorHostResponse) -> Result<Value, CliError> {
    if let Some(refusal) = refusal_of(&response) {
        return Err(refusal.into());
    }
    match (response.value, response.error) {
        (None, Some(error)) => Err(CliError::RouteFailed { message: error.message }),
        (value, _) => Ok(serde_json::to_value(value)?),
    }
}

/// The job `id` as its record in `project` ends it, waited for while an editor
/// that is closing still writes it.
fn ended_in_record(project: &Path, id: &str) -> Option<Job> {
    let deadline = Instant::now() + RECORD_WAIT;
    loop {
        let job = JobStore::read(project, id)?;
        if job.status.is_terminal() {
            return Some(job);
        }
        if Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(RECORD_POLL);
    }
}

#[cfg(test)]
#[path = "tests/router/mod.rs"]
mod tests;
