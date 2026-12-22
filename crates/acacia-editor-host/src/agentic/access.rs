//! What the caller of a `run` reaches, wherever the call is answered.

use super::*;
use acacia_editor_protocol::agentic::{not_for_agents, read_only_refusal};
use acacia_scripting_tools::RouteKind;

pub(super) struct Access {
    caller: Caller,
    read_only: bool,
}

impl Access {
    pub(super) fn of(args: &RunArguments) -> Self {
        Self {
            caller: args.caller,
            read_only: args.read_only,
        }
    }

    /// Why the caller may not run `route`, if it may not.
    pub(super) fn refusal(&self, route: &RouteDescriptor) -> Option<RouteError> {
        if !self.caller.reaches(route) {
            return Some(not_for_agents(&route.name));
        }
        (self.read_only && route.kind != RouteKind::Query).then(|| read_only_refusal(&route.name))
    }
}
