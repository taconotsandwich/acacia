//! `acacia run`, and the route it is the short form of.

use std::{path::Path, sync::Arc};

use acacia_asset::RuntimeRole;
use acacia_build::EnvOverrides;
use acacia_editor_protocol::routes::api;
use acacia_run::RunOptions;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    build::default_native_target,
    error::CliError,
    routes::{self, RouteCall, RouteReport},
};

/// The arguments of the run route.
#[derive(Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct RunArguments {
    pub profile: Option<String>,
    pub target: Option<String>,
    pub role: Option<RuntimeRole>,
    pub smoke_seconds: Option<u64>,
    pub web_port: Option<u16>,
    pub no_open: Option<bool>,
    pub inspect: Option<String>,
    pub plan: Option<String>,
}

impl RunArguments {
    /// The first argument given that a plan decides for each of its instances.
    fn decided_by_plan(&self) -> Option<&'static str> {
        [
            ("target", self.target.is_some()),
            ("role", self.role.is_some()),
            ("webPort", self.web_port.is_some()),
            ("noOpen", self.no_open.is_some()),
            ("inspect", self.inspect.is_some()),
        ]
        .into_iter()
        .find_map(|(argument, given)| given.then_some(argument))
    }
}

pub fn cmd_run(project: &Path, arguments: RunArguments) -> Result<(), CliError> {
    routes::run_in_foreground(api::PROJECT_RUN, Some(project), serde_json::to_value(arguments)?)?.finish(|_| Ok(()))
}

/// The run route.
pub(crate) fn run(call: &RouteCall) -> Result<RouteReport, CliError> {
    play(call, serde_json::from_value(call.arguments.clone())?)?;
    Ok(RouteReport {
        value: Value::Null,
        failure: None,
    })
}

/// Build what changed and run the player, or the instances of a plan, until it
/// ends or the call is cancelled.
pub(crate) fn play(call: &RouteCall, arguments: RunArguments) -> Result<(), CliError> {
    let project = call.required_project()?;
    if arguments.plan.is_some()
        && let Some(argument) = arguments.decided_by_plan()
    {
        return Err(CliError::PlanRunArgument { argument });
    }
    let profile = arguments.profile.as_deref().unwrap_or("dev").parse()?;
    let target = match arguments.target {
        Some(target) => target.parse()?,
        None => default_native_target()?,
    };
    let inspect = arguments.inspect.as_deref();
    let cancellation = Arc::clone(&call.cancellation);
    let overrides = || EnvOverrides::read(|name| std::env::var_os(name));
    let ended = if let Some(plan) = &arguments.plan {
        let smoke_seconds = arguments.smoke_seconds;
        acacia_run::cmd_run_plan(project, profile, target, plan, overrides(), smoke_seconds, cancellation)
    } else if arguments.role.unwrap_or_default().is_server() {
        if arguments.smoke_seconds.is_some() {
            return Err(CliError::ServerSmokeUnsupported);
        }
        acacia_run::cmd_run_server(project, profile, target, overrides(), inspect, cancellation)
    } else {
        let options = RunOptions {
            smoke_seconds: arguments.smoke_seconds,
            web_port: arguments.web_port,
            open_browser: !arguments.no_open.unwrap_or_default(),
            inspect,
            cancellation,
        };
        acacia_run::cmd_run(project, profile, target, options)
    };
    match ended {
        Err(_) if call.is_cancelled() => Err(CliError::Cancelled),
        ended => Ok(ended?),
    }
}
