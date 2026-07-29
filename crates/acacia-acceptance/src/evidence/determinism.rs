use crate::{
    contract::parse_canonical_seed, FixedTimestep, RandomnessControl, ScenarioDeterminism,
};

pub(super) fn validate_runtime_tags(
    tags: &[String],
    scenario_id: &str,
    expected: ScenarioDeterminism,
) -> Result<(), String> {
    let randomness_tags = tags
        .iter()
        .filter(|tag| tag.starts_with("randomness:") || tag.starts_with("seed:"))
        .map(String::as_str)
        .collect::<Vec<_>>();
    let randomness = match randomness_tags.as_slice() {
        [] => None,
        ["randomness:none"] => Some(RandomnessControl::None),
        [tag] => {
            let value = tag.strip_prefix("seed:").ok_or_else(|| {
                format!(
                    "runtime determinism metadata for `{scenario_id}` carries malformed \
                     randomness tag `@{tag}`"
                )
            })?;
            Some(RandomnessControl::Seed(
                parse_canonical_seed(value).map_err(|error| {
                    format!(
                        "runtime determinism metadata for `{scenario_id}` carries malformed seed \
                         tag `@{tag}`: {error}"
                    )
                })?,
            ))
        }
        _ => {
            return Err(format!(
                "runtime determinism metadata for `{scenario_id}` carries duplicate randomness \
                 control tags"
            ));
        }
    };
    let timestep_tags = tags
        .iter()
        .filter_map(|tag| tag.strip_prefix("timestep:"))
        .collect::<Vec<_>>();
    let fixed_timestep = match timestep_tags.as_slice() {
        [] => None,
        [value] => Some(FixedTimestep::parse(value).map_err(|error| {
            format!(
                "runtime determinism metadata for `{scenario_id}` carries malformed fixed \
                 timestep tag `@timestep:{value}`: {error}"
            )
        })?),
        _ => {
            return Err(format!(
                "runtime determinism metadata for `{scenario_id}` carries duplicate fixed \
                 timestep tags"
            ));
        }
    };
    let actual = ScenarioDeterminism {
        randomness,
        fixed_timestep,
    };
    if actual != expected {
        return Err(format!(
            "runtime determinism metadata for `{scenario_id}` does not exactly match validated \
             tags {:?}",
            expected.tags()
        ));
    }
    Ok(())
}
