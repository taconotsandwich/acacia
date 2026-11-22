use std::collections::{BTreeMap, BTreeSet};

use super::EnvValue;

pub(super) type Definitions = BTreeMap<String, BTreeMap<String, String>>;

pub(super) fn load() -> Result<Definitions, String> {
    serde_json::from_str(include_str!("../../../../.config/just/fixture-env.json"))
        .map_err(|error| format!("shared fixture environment: {error}"))
}

pub(super) fn resolve(
    what: &str,
    names: Option<&str>,
    definitions: &Definitions,
) -> Result<BTreeMap<String, EnvValue>, String> {
    let Some(names) = names else {
        return Ok(BTreeMap::new());
    };
    let mut env = BTreeMap::new();
    let mut seen = BTreeSet::new();
    for name in names.split(',') {
        let values = definitions
            .get(name)
            .ok_or_else(|| format!("{what}: unknown fixture environment `{name}`"))?;
        if !seen.insert(name) {
            return Err(format!(
                "{what}: fixture environment `{name}` is named twice"
            ));
        }
        env.extend(
            values
                .iter()
                .map(|(key, path)| (key.clone(), EnvValue::Workspace(path.clone()))),
        );
    }
    Ok(env)
}
