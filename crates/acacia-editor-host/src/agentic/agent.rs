//! What a caller that is an agent reaches: the routes marked `agent`, those a
//! script declares among them.
use super::*;

pub(super) fn reaches(caller: Caller, route: &RouteDescriptor) -> bool {
    match caller {
        Caller::Client => true,
        Caller::Agent => route.agent,
    }
}

pub(super) fn refusal(operation: &str) -> AgenticError {
    AgenticError::new(
        "not_for_agents",
        format!("{operation} is not available to an agent caller"),
    )
}
