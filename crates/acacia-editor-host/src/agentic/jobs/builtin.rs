//! The tools every session has, whatever its project loads.

use super::*;
use acacia_scripting_tools::RouteScope;

/// The job a cancel call names, stopped. Answers with that job's state.
pub(in crate::agentic) fn cancel_call(
    board: &Board,
    args: Value,
    project: Option<&std::path::Path>,
) -> Result<Value, AgenticError> {
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct Cancel {
        job_id: String,
    }
    let args: Cancel =
        serde_json::from_value(args).map_err(|error| AgenticError::new("invalid_arguments", error.to_string()))?;
    board.cancel(&args.job_id, project)
}

pub(in crate::agentic) fn cancel_descriptor() -> RouteDescriptor {
    RouteDescriptor {
        name: routes::api::EDITOR_SESSION_JOBS_CANCEL.into(),
        description: "Request cooperative cancellation of an invocation, answering with that invocation's state. Completed edits are retained; observe the job until terminal.".into(),
        scope: RouteScope::Session,
        kind: RouteKind::Mutation,
        agent: true,
        input_schema: json!({"type":"object","properties":{"jobId":{"type":"string"}},"required":["jobId"],"additionalProperties":false}),
        output_schema: json!({"type":"object"}),
    }
}

pub(in crate::agentic) fn artifact_descriptor() -> RouteDescriptor {
    RouteDescriptor {
        name: routes::api::PROJECT_JOBS_READ_ARTIFACT.into(),
        description: "Read one page of a result too large to return whole. A truncated result names its artifact; follow nextOffset until it is null. Works after the session that ran the job has ended.".into(),
        scope: RouteScope::Project,
        kind: RouteKind::Query,
        agent: true,
        input_schema: json!({"type":"object","properties":{"artifact":{"type":"string"},"offset":{"type":"integer","minimum":0},"maxBytes":{"type":"integer","minimum":1,"maximum":1048576}},"required":["artifact"],"additionalProperties":false}),
        output_schema: json!({"type":"object","properties":{"text":{"type":"string"},"offset":{"type":"integer"},"nextOffset":{"type":["integer","null"]},"totalBytes":{"type":"integer"}}}),
    }
}

pub(in crate::agentic) fn status_descriptor() -> RouteDescriptor {
    RouteDescriptor {
        name: routes::api::EDITOR_SESSION_STATUS.into(),
        description: "Whether the session can take work now: ready is true with a project open, scripts settled and no build or import running. Reports the play and script states and the revisions expectRevision compares. Answers even while the session is busy.".into(),
        scope: RouteScope::Session,
        kind: RouteKind::Query,
        agent: true,
        input_schema: json!({"type":"object","properties":{},"additionalProperties":false}),
        output_schema: json!({"type":"object","properties":{"ready":{"type":"boolean"},"projectOpen":{"type":"boolean"},"session":{"type":"string"},"mode":{"type":"string"},"play":{"type":"string"},"scripts":{"type":"string"},"activeJobs":{"type":"integer"},"dirty":{"type":"boolean"},"worldRevision":{"type":"integer"},"assetsRevision":{"type":"integer"}}}),
    }
}

pub(in crate::agentic) fn read_only_refusal(operation: &str) -> AgenticError {
    AgenticError::new(
        "read_only",
        format!("{operation} is not a query, and this caller may only read"),
    )
}
