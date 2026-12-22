//! The answers of `acacia mcp`: each call goes where the router sends it, and
//! what this process runs is a job of this server.

use std::{
    future::Future,
    path::PathBuf,
    pin::Pin,
    sync::{Arc, atomic::AtomicBool},
};

use acacia_editor_client::EditorClient;
use acacia_editor_mcp::{HostError, ToolCall, ToolHost};
use acacia_editor_protocol::{
    EditorHostResponse,
    agentic::{ListArguments, ObserveArguments, RunArguments, response},
    jobs::Job,
};
use acacia_launcher::store::LauncherStore;
use serde_json::{Value, json};

use super::jobs::HostedJobs;
use crate::{
    error::CliError,
    router::{self, Sent, Target},
    routes::hosted_run::HostedRun,
};

/// What one server answers with.
pub struct RouteHost {
    pub project: Option<PathBuf>,
    /// The one editor this server stays with, whichever has the project open.
    pub editor: Option<EditorClient>,
    /// What Launcher routes act on.
    pub launcher: LauncherStore,
    pub jobs: Arc<HostedJobs>,
}

impl ToolHost for RouteHost {
    fn answer(
        &self,
        call: ToolCall,
    ) -> Pin<Box<dyn Future<Output = Result<EditorHostResponse, HostError>> + Send + '_>> {
        Box::pin(async move {
            let answered = match call {
                ToolCall::List(args) => self.list(args).await,
                ToolCall::Run(run) => self.run(run).await,
                ToolCall::Observe(args) => self.observe(args).await,
            };
            match answered {
                Err(CliError::RouteRefused(refusal)) => Ok(response(Err(refusal))),
                answered => answered.map_err(Into::into),
            }
        })
    }
}

impl RouteHost {
    fn target(&self) -> Target<'_> {
        Target {
            project: self.project.as_deref(),
            editor: self.editor.as_ref(),
        }
    }

    async fn list(&self, args: ListArguments) -> Result<EditorHostResponse, CliError> {
        let listing = router::list(self.target(), &args).await?;
        Ok(response(Ok(listing.page)))
    }

    async fn run(&self, run: RunArguments) -> Result<EditorHostResponse, CliError> {
        let destination = router::destination(&run)?;
        if let Some(id) = router::cancelled_by(&run).filter(|id| self.jobs.gave(id)) {
            return Ok(response(Ok(self.jobs.cancel(id)?)));
        }
        match router::send(self.target(), &run, destination).await? {
            Sent::Answered(_, answer) => Ok(answer),
            Sent::Here => Ok(response(Ok(self.run_here(&run)?))),
        }
    }

    /// The job this process runs `run` as, or the answer of a question.
    fn run_here(&self, run: &RunArguments) -> Result<Value, CliError> {
        let max_bytes = run.bounded_max_bytes()?;
        let hosted = HostedRun::of(run, Some(&self.launcher))?;
        if !hosted.is_question() {
            return Ok(json!(self.jobs.start(hosted, max_bytes)?));
        }
        let question = hosted.label().to_owned();
        let reply = hosted.run(self.project.as_deref(), &Arc::new(AtomicBool::new(false)), None);
        match reply.error {
            Some(error) => Err(error),
            None => Ok(json!(Job::already_over(&question, json!(reply.value)))),
        }
    }

    /// An editor tells of its jobs, and this server of its own. What neither runs
    /// any more is in the records of the project.
    async fn observe(&self, args: ObserveArguments) -> Result<EditorHostResponse, CliError> {
        let is_own = args
            .job_id
            .as_deref()
            .or(args.cursor.as_deref())
            .is_some_and(|name| self.jobs.gave(name));
        if !is_own && let Some(answer) = router::observe_in_editor(self.target(), &args).await? {
            return Ok(answer);
        }
        let page = router::observe_here(&args, |args| self.jobs.observe(args)).await?;
        Ok(response(Ok(page)))
    }
}

#[cfg(test)]
#[path = "../tests/mcp/host.rs"]
mod tests;
