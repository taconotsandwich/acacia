use std::{collections::BTreeMap, sync::OnceLock};

use acacia_acceptance::{FixtureIdentity, FixtureSourceKind};

mod lifecycle;
mod physics;

static FIXTURE_IDENTITIES: OnceLock<BTreeMap<String, FixtureIdentity>> = OnceLock::new();

#[allow(
    dead_code,
    reason = "shared step modules are also compiled by the registry-only feature_contract target"
)]
pub(crate) fn install_fixture_identities(
    fixtures: BTreeMap<String, FixtureIdentity>,
) -> Result<(), String> {
    FIXTURE_IDENTITIES
        .set(fixtures)
        .map_err(|_| "acceptance fixture identities were installed more than once".to_owned())
}

fn fixture_identity(source_kind: FixtureSourceKind, name: &str) -> FixtureIdentity {
    let fixtures = FIXTURE_IDENTITIES
        .get()
        .expect("acceptance fixture identities must be installed before scenarios run");
    let mut matching = fixtures
        .values()
        .filter(|identity| identity.source_kind == source_kind && identity.name == name);
    let identity = matching.next().unwrap_or_else(|| {
        panic!(
            "{} fixture project `{name}` was not bound before execution",
            source_kind.as_str()
        )
    });
    assert!(
        matching.all(|candidate| candidate == identity),
        "fixture project `{name}` resolved to conflicting source identities"
    );
    identity.clone()
}
