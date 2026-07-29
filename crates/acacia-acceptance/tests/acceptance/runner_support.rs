use acacia_acceptance::{
    AcceptanceEnvironment, AutomationMode, ExecutionTarget, GherkinScenarioId, PlatformTarget,
};

pub(crate) const AUTOMATION_ENV: &str = "ACACIA_ACCEPTANCE_AUTOMATION";
pub(crate) const ENVIRONMENT_ENV: &str = "ACACIA_ACCEPTANCE_ENVIRONMENT";
pub(crate) const TARGET_ENV: &str = "ACACIA_ACCEPTANCE_TARGET";

pub(crate) fn runtime_scenario_id(tags: &[String]) -> Result<GherkinScenarioId, String> {
    let ids = tags
        .iter()
        .filter_map(|tag| tag.strip_prefix("scenario:"))
        .collect::<Vec<_>>();
    let [id] = ids.as_slice() else {
        return Err(format!(
            "runtime scenario must carry exactly one scenario ID, found {}",
            ids.len()
        ));
    };
    GherkinScenarioId::parse(*id)
        .map_err(|error| format!("runtime scenario ID `{id}` is invalid: {error}"))
}

pub(crate) fn execution_target() -> Result<ExecutionTarget, String> {
    let arguments = std::env::args_os().skip(1).collect::<Vec<_>>();
    if !arguments.is_empty() {
        return Err(format!(
            "runner arguments are not permitted; select execution only with {AUTOMATION_ENV} and \
             {ENVIRONMENT_ENV}; received {arguments:?}"
        ));
    }
    let automation = std::env::var_os(AUTOMATION_ENV)
        .ok_or_else(|| format!("{AUTOMATION_ENV} must select `automated`"))?
        .into_string()
        .map_err(|_| format!("{AUTOMATION_ENV} must be valid UTF-8"))?
        .parse::<AutomationMode>()?;
    if automation != AutomationMode::Automated {
        return Err(format!(
            "{AUTOMATION_ENV}=manual requires explicit human evidence and cannot use the \
             automated Cucumber runner"
        ));
    }
    let environment = std::env::var_os(ENVIRONMENT_ENV)
        .ok_or_else(|| format!("{ENVIRONMENT_ENV} must select a primary environment"))?
        .into_string()
        .map_err(|_| format!("{ENVIRONMENT_ENV} must be valid UTF-8"))?
        .parse::<AcceptanceEnvironment>()?;
    let platform_target = std::env::var_os(TARGET_ENV)
        .map(|value| {
            value
                .into_string()
                .map_err(|_| format!("{TARGET_ENV} must be valid UTF-8"))?
                .parse::<PlatformTarget>()
        })
        .transpose()?;
    match (environment, platform_target) {
        (AcceptanceEnvironment::Platform, Some(platform_target)) => {
            Ok(ExecutionTarget::for_platform(automation, platform_target))
        }
        (AcceptanceEnvironment::Platform, None) => Err(format!(
            "{TARGET_ENV} must select an exact platform target for the platform environment"
        )),
        (_, Some(_)) => Err(format!(
            "{TARGET_ENV} is forbidden outside the platform environment"
        )),
        (_, None) => Ok(ExecutionTarget::new(automation, environment)),
    }
}
