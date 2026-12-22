//! The routes a run can reach from here.

use std::path::Path;

use acacia_editor_client::ask_open_editor;
use acacia_editor_protocol::{
    agentic::{Caller, ListArguments, MAX_LIST_LIMIT, list_tools, not_for_agents, route_descriptor},
    routes::api,
};
use acacia_scripting_tools::RouteDescriptor;
use serde_json::Value;

use super::{answer_of, no_editor_for};
use crate::{error::CliError, routes};

/// One page of routes.
pub struct Listing {
    pub page: Value,
    /// An editor has the project open, so the routes of its session are among
    /// those the page is one of.
    pub has_session: bool,
}

/// The page `args` select of the Launcher and Project routes and of all that the
/// editor with `project` open has loaded, in the order of their names.
pub async fn list(project: Option<&Path>, args: &ListArguments) -> Result<Listing, CliError> {
    routes::load_registry();
    let mut tools: Vec<_> = routes::served().map(route_descriptor).collect();
    let loaded = match &args.operation {
        Some(operation) if tools.iter().any(|tool| tool.name == *operation) => None,
        Some(operation) => return described_by_editor(project, operation, args).await,
        None => match project {
            Some(project) => loaded_in_editor(project, args.caller).await?,
            None => None,
        },
    };
    let has_session = loaded.is_some();
    tools.extend(loaded.unwrap_or_default());
    // The sort keeps the order of equals, so of a route both serve, the one of
    // the editor goes.
    tools.sort_by(|one, other| one.name.cmp(&other.name));
    tools.dedup_by(|later, first| later.name == first.name);
    let page = list_tools(args, tools, |tool| tool, not_for_agents)?;
    Ok(Listing { page, has_session })
}

/// The page of the one `operation`, which only an editor can serve.
async fn described_by_editor(
    project: Option<&Path>,
    operation: &str,
    args: &ListArguments,
) -> Result<Listing, CliError> {
    let answered = match project {
        Some(project) => ask_open_editor(project, api::AGENTIC_LIST, serde_json::to_value(args)?).await?,
        None => None,
    };
    let (_, response) = answered.ok_or_else(|| no_editor_for(project, operation))?;
    Ok(Listing {
        page: answer_of(response)?,
        has_session: true,
    })
}

/// Every tool the editor with `project` open lists to `caller`, or `None` when
/// no editor has it open.
async fn loaded_in_editor(project: &Path, caller: Caller) -> Result<Option<Vec<RouteDescriptor>>, CliError> {
    let mut args = ListArguments {
        schema: true,
        limit: Some(MAX_LIST_LIMIT),
        caller,
        ..Default::default()
    };
    let Some((mut editor, response)) =
        ask_open_editor(project, api::AGENTIC_LIST, serde_json::to_value(&args)?).await?
    else {
        return Ok(None);
    };
    let mut page = answer_of(response)?;
    let mut tools: Vec<RouteDescriptor> = Vec::new();
    loop {
        tools.append(&mut serde_json::from_value(page["tools"].take())?);
        let Some(next) = page["nextOffset"].as_u64().and_then(|next| usize::try_from(next).ok()) else {
            return Ok(Some(tools));
        };
        args.offset = next;
        page = answer_of(editor.invoke(api::AGENTIC_LIST, serde_json::to_value(&args)?).await?)?;
    }
}

#[cfg(test)]
#[path = "../tests/router/listing.rs"]
mod tests;
