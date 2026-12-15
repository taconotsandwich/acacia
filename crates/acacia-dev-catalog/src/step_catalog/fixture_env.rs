use std::collections::{BTreeMap, BTreeSet};

use super::{EnvValue, RecipeError};

pub(super) type Definitions = BTreeMap<String, BTreeMap<String, String>>;

pub(super) fn load() -> Result<Definitions, super::StepCatalogError> {
    serde_json::from_str(include_str!("../../../../.config/just/fixture-env.json"))
        .map_err(super::StepCatalogError::ParseFixtureEnv)
}

pub(super) fn resolve(
    what: &str,
    names: Option<&str>,
    definitions: &Definitions,
) -> Result<BTreeMap<String, EnvValue>, RecipeError> {
    let Some(names) = names else {
        return Ok(BTreeMap::new());
    };
    let mut env = BTreeMap::new();
    let mut seen = BTreeSet::new();
    for name in names.split(',') {
        let values = definitions.get(name).ok_or_else(|| RecipeError::UnknownFixtureEnv {
            recipe: what.to_owned(),
            name: name.to_owned(),
        })?;
        if !seen.insert(name) {
            return Err(RecipeError::DuplicateFixtureEnv {
                recipe: what.to_owned(),
                name: name.to_owned(),
            });
        }
        env.extend(
            values
                .iter()
                .map(|(key, path)| (key.clone(), EnvValue::Workspace(path.clone()))),
        );
    }
    Ok(env)
}
