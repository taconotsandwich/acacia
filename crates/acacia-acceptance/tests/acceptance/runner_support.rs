use acacia_acceptance::GherkinScenarioId;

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
