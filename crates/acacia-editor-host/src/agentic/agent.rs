//! What a caller that is an agent reaches: the routes marked `agent`, and
//! every tool that is no route, such as the job tools and those an extension
//! declares.
use super::*;

pub(super) fn reaches(caller: Caller, operation: &str) -> bool {
    match caller {
        Caller::Client => true,
        Caller::Agent => routes::route_spec(operation).is_none_or(|spec| spec.agent),
    }
}

pub(super) fn refusal(operation: &str) -> AgenticError {
    AgenticError::new(
        "not_for_agents",
        format!("{operation} is not available to an agent caller"),
    )
}
