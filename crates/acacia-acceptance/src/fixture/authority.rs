use std::{collections::BTreeMap, path::Path};

use crate::contract::{FixtureLayout, ReviewedFeatureCorpus, ScenarioInputAuthority};

use super::{
    FixtureIdentity, FixtureIsolationError, FixtureSourceKind, collect_scenario_fixture_selections,
    identify_fixture_directory_source, identify_fixture_source,
};

pub fn resolve_scenario_fixtures(
    reviewed: &ReviewedFeatureCorpus,
    local_fixtures: &Path,
    shared_samples: &Path,
) -> Result<BTreeMap<String, FixtureIdentity>, FixtureIsolationError> {
    validate_authored_fixture_selections(reviewed)?;
    let mut identities_by_source: BTreeMap<
        (FixtureSourceKind, String, FixtureLayout),
        FixtureIdentity,
    > = BTreeMap::new();
    let mut scenarios = BTreeMap::new();
    for entry in reviewed.catalog().entries() {
        let ScenarioInputAuthority::Fixture {
            source_kind,
            name,
            layout,
        } = entry.input_authority()
        else {
            continue;
        };
        let cache_key = (*source_kind, name.clone(), *layout);
        let identity = if let Some(identity) = identities_by_source.get(&cache_key) {
            identity.clone()
        } else {
            let identity = match layout {
                FixtureLayout::Project => {
                    identify_fixture_source(name, *source_kind, local_fixtures, shared_samples)?
                }
                FixtureLayout::Directory => identify_fixture_directory_source(
                    name,
                    *source_kind,
                    local_fixtures,
                    shared_samples,
                )?,
            };
            identities_by_source.insert(cache_key, identity.clone());
            identity
        };
        scenarios.insert(entry.scenario_id().as_str().to_owned(), identity);
    }
    Ok(scenarios)
}

pub(crate) fn validate_scenario_fixture_inventory(
    reviewed: &ReviewedFeatureCorpus,
    fixtures: &BTreeMap<String, FixtureIdentity>,
) -> Result<(), FixtureIsolationError> {
    validate_authored_fixture_selections(reviewed)?;
    let expected = reviewed
        .catalog()
        .entries()
        .iter()
        .filter_map(|entry| match entry.input_authority() {
            ScenarioInputAuthority::Constructed => None,
            ScenarioInputAuthority::Fixture {
                source_kind, name, ..
            } => Some((
                entry.scenario_id().as_str().to_owned(),
                (*source_kind, name.clone()),
            )),
        })
        .collect::<BTreeMap<_, _>>();
    let expected_ids = expected.keys().map(String::as_str).collect::<Vec<_>>();
    let actual_ids = fixtures.keys().map(String::as_str).collect::<Vec<_>>();
    if expected_ids != actual_ids {
        return Err(FixtureIsolationError::new(format!(
            "fixture identity inventory differs from explicit reviewed bindings; \
             expected={expected_ids:?}, actual={actual_ids:?}"
        )));
    }
    for (scenario_id, fixture) in fixtures {
        let (source_kind, fixture_name) = expected
            .get(scenario_id)
            .expect("exact fixture scenario inventory was checked");
        if fixture.source_kind != *source_kind || fixture.name != *fixture_name {
            return Err(FixtureIsolationError::new(format!(
                "fixture identity for scenario `{scenario_id}` is {} `{}`; expected {} `{}`",
                fixture.source_kind.as_str(),
                fixture.name,
                source_kind.as_str(),
                fixture_name
            )));
        }
    }
    Ok(())
}

fn validate_authored_fixture_selections(
    reviewed: &ReviewedFeatureCorpus,
) -> Result<(), FixtureIsolationError> {
    let authored = collect_scenario_fixture_selections(reviewed.features())?;
    for (scenario_id, selection) in authored {
        let Some((source_kind, fixture_name)) = selection else {
            continue;
        };
        let entry = reviewed
            .catalog()
            .entries()
            .iter()
            .find(|entry| entry.scenario_id().as_str() == scenario_id)
            .ok_or_else(|| {
                FixtureIsolationError::new(format!(
                    "authored fixture scenario `{scenario_id}` is absent from the reviewed catalog"
                ))
            })?;
        match entry.input_authority() {
            ScenarioInputAuthority::Fixture {
                source_kind: expected_kind,
                name: expected_name,
                ..
            } if *expected_kind == source_kind && expected_name == &fixture_name => {}
            authority => {
                return Err(FixtureIsolationError::new(format!(
                    "authored fixture binding for scenario `{scenario_id}` is {} `{fixture_name}`, \
                     but the reviewed input authority is {authority:?}",
                    source_kind.as_str()
                )));
            }
        }
    }
    Ok(())
}
