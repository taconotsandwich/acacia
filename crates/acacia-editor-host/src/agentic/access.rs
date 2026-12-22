//! What the caller of a `run` reaches, wherever the call is answered.

use super::*;
use acacia_scripting_tools::RouteKind;

pub(super) struct Access {
    #[cfg(feature = "acacia-agent")]
    caller: Caller,
    read_only: bool,
}

impl Access {
    pub(super) fn of(args: &RunArguments) -> Self {
        Self {
            #[cfg(feature = "acacia-agent")]
            caller: args.caller,
            read_only: args.read_only,
        }
    }

    /// Why the caller may not run `route`, if it may not.
    pub(super) fn refusal(&self, route: &RouteDescriptor) -> Option<RouteError> {
        #[cfg(feature = "acacia-agent")]
        if !agent::reaches(self.caller, route) {
            return Some(agent::refusal(&route.name));
        }
        (self.read_only && route.kind != RouteKind::Query).then(|| {
            RouteError::new(
                "read_only",
                format!("{} is not a query, and this caller may only read", route.name),
            )
        })
    }
}
