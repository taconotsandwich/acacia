use std::{collections::BTreeMap, fs, path::Path};

use cucumber::gherkin::{Feature, GherkinEnv};

use super::*;

fn resolve_declared_scenario_fixtures(
    features: &[Feature],
    local_fixtures: &Path,
    shared_samples: &Path,
) -> Result<BTreeMap<String, FixtureIdentity>, FixtureIsolationError> {
    let selections = collect_scenario_fixture_selections(features)?;
    let mut scenarios = BTreeMap::new();
    for (scenario_id, selection) in selections {
        let Some((source_kind, fixture_name)) = selection else {
            continue;
        };
        let identity =
            identify_fixture_source(&fixture_name, source_kind, local_fixtures, shared_samples)?;
        scenarios.insert(scenario_id, identity);
    }
    Ok(scenarios)
}

fn validate_declared_scenario_fixture_inventory(
    features: &[Feature],
    fixtures: &BTreeMap<String, FixtureIdentity>,
) -> Result<(), FixtureIsolationError> {
    let expected = collect_scenario_fixture_selections(features)?
        .into_iter()
        .filter_map(|(scenario_id, selection)| selection.map(|selection| (scenario_id, selection)))
        .collect::<BTreeMap<_, _>>();
    let expected_ids = expected.keys().map(String::as_str).collect::<Vec<_>>();
    let actual_ids = fixtures.keys().map(String::as_str).collect::<Vec<_>>();
    if expected_ids != actual_ids {
        return Err(FixtureIsolationError::new(format!(
            "fixture identity inventory differs from explicit authored bindings; \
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

fn source_fixture() -> ScenarioTempDir {
    let source = ScenarioTempDir::create().unwrap();
    populate_source_fixture(&source);
    source
}

fn populate_source_fixture(source: &ScenarioTempDir) {
    fs::write(
        source.path().join("acacia.toml"),
        b"[project]\nname = \"fixture\"\n",
    )
    .unwrap();
    fs::create_dir(source.path().join("assets")).unwrap();
    fs::write(source.path().join("assets/data.bin"), [0, 1, 2, 0xff, 0x7f]).unwrap();
}

#[test]
fn mutating_the_working_copy_does_not_mutate_the_source() {
    let source = source_fixture();
    let source_file = source.path().join("assets/data.bin");
    let original = fs::read(&source_file).unwrap();
    let workspace = FixtureWorkspace::copy_from(source.path()).unwrap();

    fs::write(
        workspace.working_root().join("assets/data.bin"),
        b"changed by scenario",
    )
    .unwrap();

    assert_eq!(fs::read(source_file).unwrap(), original);
    assert_eq!(
        workspace.source_root(),
        fs::canonicalize(source.path()).unwrap()
    );
    assert_ne!(workspace.source_root(), workspace.working_root());
}

#[test]
fn concurrent_scenarios_receive_distinct_working_roots() {
    let source = source_fixture();
    let first = FixtureWorkspace::copy_from(source.path()).unwrap();
    let second = FixtureWorkspace::copy_from(source.path()).unwrap();

    assert_ne!(first.scenario_root(), second.scenario_root());
    assert_ne!(first.working_root(), second.working_root());
    assert_eq!(
        fs::read(first.working_root().join("assets/data.bin")).unwrap(),
        fs::read(second.working_root().join("assets/data.bin")).unwrap()
    );
}

#[test]
fn stale_files_do_not_leak_and_scenario_roots_are_cleaned_up() {
    let source = source_fixture();
    let first_root;
    {
        let first = FixtureWorkspace::copy_from(source.path()).unwrap();
        first_root = first.scenario_root().to_owned();
        fs::write(first.working_root().join("stale.cache"), b"stale").unwrap();
    }
    assert!(!first_root.exists());

    let second = FixtureWorkspace::copy_from(source.path()).unwrap();
    let second_root = second.scenario_root().to_owned();
    assert_ne!(first_root, second_root);
    assert!(!second.working_root().join("stale.cache").exists());
    drop(second);
    assert!(!second_root.exists());
}

#[test]
fn traversal_fixture_names_fail_before_source_resolution() {
    for name in [
        "",
        ".",
        "..",
        "../core",
        "nested/core",
        r"nested\core",
        "/absolute",
    ] {
        let error = resolve_fixture_source(
            name,
            FixtureSourceKind::Local,
            Path::new("/unused"),
            Path::new("/unused"),
        )
        .expect_err("path-like fixture names must fail closed");
        assert!(error.to_string().contains("fixture name"));
    }
}

#[cfg(unix)]
#[test]
fn source_and_nested_symlinks_fail_closed() {
    use std::os::unix::fs::symlink;

    let source = source_fixture();
    let links = ScenarioTempDir::create().unwrap();
    let source_link = links.path().join("source-link");
    symlink(source.path(), &source_link).unwrap();
    let root_error = FixtureWorkspace::copy_from(&source_link).unwrap_err();
    assert!(root_error.to_string().contains("symbolic link"));

    symlink(
        source.path().join("assets/data.bin"),
        source.path().join("assets/data-link.bin"),
    )
    .unwrap();
    let nested_error = FixtureWorkspace::copy_from(source.path()).unwrap_err();
    assert!(nested_error.to_string().contains("symbolic link"));
}

#[cfg(unix)]
#[test]
fn non_regular_fixture_entries_fail_closed() {
    use std::os::unix::net::UnixListener;

    let source = ScenarioTempDir::create_under(Path::new("/tmp")).unwrap();
    populate_source_fixture(&source);
    let _listener = UnixListener::bind(source.path().join("fixture.socket")).unwrap();
    let error = FixtureWorkspace::copy_from(source.path()).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("not a regular file or directory")
    );
}

#[cfg(unix)]
#[test]
fn binary_bytes_and_executable_permissions_are_preserved() {
    use std::os::unix::fs::PermissionsExt as _;

    let source = source_fixture();
    let executable = source.path().join("run-fixture");
    let bytes = [b'#', b'!', 0, 0xff, b'\n'];
    fs::write(&executable, bytes).unwrap();
    let mut permissions = fs::metadata(&executable).unwrap().permissions();
    permissions.set_mode(0o751);
    fs::set_permissions(&executable, permissions).unwrap();

    let workspace = FixtureWorkspace::copy_from(source.path()).unwrap();
    let copied = workspace.working_root().join("run-fixture");
    assert_eq!(fs::read(&copied).unwrap(), bytes);
    assert_eq!(
        fs::metadata(copied).unwrap().permissions().mode() & 0o777,
        0o751
    );
}

#[test]
fn fixture_identity_binds_canonical_source_and_exact_file_bytes() {
    let source = source_fixture();
    let local = ScenarioTempDir::create().unwrap();
    let shared = ScenarioTempDir::create().unwrap();
    let fixture = local.path().join("bound");
    fs::rename(source.path(), &fixture).unwrap();

    let first = identify_fixture_source(
        "bound",
        FixtureSourceKind::Local,
        local.path(),
        shared.path(),
    )
    .unwrap();
    assert_eq!(first.source_path, fs::canonicalize(&fixture).unwrap());
    assert_eq!(
        first
            .files
            .iter()
            .map(|file| file.relative_path.as_str())
            .collect::<Vec<_>>(),
        ["acacia.toml", "assets/data.bin"]
    );
    assert_eq!(first.files[1].byte_length, 5);
    assert_eq!(first.files[1].contents, [0, 1, 2, 0xff, 0x7f]);

    fs::write(fixture.join("assets/data.bin"), [0, 1, 9, 0xff, 0x7f]).unwrap();
    let mutated = identify_fixture_source(
        "bound",
        FixtureSourceKind::Local,
        local.path(),
        shared.path(),
    )
    .unwrap();
    assert_ne!(mutated.content_digest, first.content_digest);
    assert_ne!(
        mutated.files[1].content_digest,
        first.files[1].content_digest
    );
    assert_ne!(mutated.files[1].contents, first.files[1].contents);
}

#[test]
fn captured_fixture_identity_rejects_missing_extra_and_changed_files() {
    let source = source_fixture();
    let local = ScenarioTempDir::create().unwrap();
    let shared = ScenarioTempDir::create().unwrap();
    let fixture = local.path().join("bound");
    fs::rename(source.path(), &fixture).unwrap();
    let identity = identify_fixture_source(
        "bound",
        FixtureSourceKind::Local,
        local.path(),
        shared.path(),
    )
    .unwrap();
    identity.validate_current_source().unwrap();

    let extra = fixture.join("assets/extra.bin");
    fs::write(&extra, b"extra").unwrap();
    assert!(identity.validate_current_source().is_err());
    fs::remove_file(extra).unwrap();

    let data = fixture.join("assets/data.bin");
    fs::write(&data, b"changed").unwrap();
    assert!(identity.validate_current_source().is_err());
    fs::remove_file(data).unwrap();
    assert!(identity.validate_current_source().is_err());
}

#[test]
fn fixture_inventory_digest_is_independent_of_checkout_location() {
    let source = source_fixture();
    let local = ScenarioTempDir::create().unwrap();
    let shared = ScenarioTempDir::create().unwrap();
    let fixture = local.path().join("bound");
    fs::rename(source.path(), &fixture).unwrap();
    let identity = identify_fixture_source(
        "bound",
        FixtureSourceKind::Local,
        local.path(),
        shared.path(),
    )
    .unwrap();
    let mut relocated = identity.clone();
    relocated.source_path = Path::new("/different/checkout/tests/fixtures/bound").to_owned();
    let original_inventory = BTreeMap::from([("scenario-001".to_owned(), identity)]);
    let relocated_inventory = BTreeMap::from([("scenario-001".to_owned(), relocated)]);

    assert_eq!(
        fixture_inventory_digest(&original_inventory).unwrap(),
        fixture_inventory_digest(&relocated_inventory).unwrap()
    );
}

#[test]
fn fixture_resolution_distinguishes_fixtureless_and_explicitly_bound_scenarios() {
    let source = source_fixture();
    let local = ScenarioTempDir::create().unwrap();
    let shared = ScenarioTempDir::create().unwrap();
    fs::rename(source.path(), local.path().join("bound")).unwrap();
    let feature = Feature::parse(
        "\
Feature: fixture authority

  @scenario:fixtureless-001
  Scenario: programmatic scenario
    Given a programmatic seed

  @scenario:bound-001
  Scenario: file-bound scenario
    Given the local fixture project bound
",
        GherkinEnv::default(),
    )
    .unwrap();

    let features = [feature];
    let fixtures =
        resolve_declared_scenario_fixtures(&features, local.path(), shared.path()).unwrap();
    assert_eq!(
        fixtures.keys().map(String::as_str).collect::<Vec<_>>(),
        ["bound-001"]
    );
    assert_eq!(fixtures["bound-001"].name, "bound");
    validate_declared_scenario_fixture_inventory(&features, &fixtures).unwrap();

    let mut missing = fixtures.clone();
    missing.clear();
    assert!(validate_declared_scenario_fixture_inventory(&features, &missing).is_err());

    let mut unexpected = fixtures.clone();
    unexpected.insert("fixtureless-001".to_owned(), fixtures["bound-001"].clone());
    assert!(validate_declared_scenario_fixture_inventory(&features, &unexpected).is_err());

    let mut wrong_authority = fixtures;
    wrong_authority.get_mut("bound-001").unwrap().source_kind = FixtureSourceKind::Shared;
    assert!(validate_declared_scenario_fixture_inventory(&features, &wrong_authority).is_err());
}

#[test]
fn fixture_resolution_rejects_multiple_explicit_bindings() {
    let local = ScenarioTempDir::create().unwrap();
    let shared = ScenarioTempDir::create().unwrap();
    let feature = Feature::parse(
        "\
Feature: fixture authority

  @scenario:ambiguous-001
  Scenario: ambiguous file authority
    Given the local fixture project first
    And the shared sample project second
",
        GherkinEnv::default(),
    )
    .unwrap();

    let error =
        resolve_declared_scenario_fixtures(&[feature], local.path(), shared.path()).unwrap_err();
    assert!(error.to_string().contains("at most one explicit"));
}

#[test]
fn empty_fixture_inventory_has_a_stable_bound_digest() {
    let empty = BTreeMap::new();
    let first = fixture_inventory_digest(&empty).unwrap();
    let second = fixture_inventory_digest(&empty).unwrap();
    assert_eq!(first, second);
}

#[test]
fn fixture_resolution_rejects_duplicate_fixtureless_scenario_ids() {
    let local = ScenarioTempDir::create().unwrap();
    let shared = ScenarioTempDir::create().unwrap();
    let feature = Feature::parse(
        "\
Feature: fixture authority

  @scenario:duplicate-001
  Scenario: first
    Given a programmatic seed

  @scenario:duplicate-001
  Scenario: second
    Given another programmatic seed
",
        GherkinEnv::default(),
    )
    .unwrap();

    let error =
        resolve_declared_scenario_fixtures(&[feature], local.path(), shared.path()).unwrap_err();
    assert!(error.to_string().contains("duplicate scenario ID"));
}

#[test]
fn fixture_identity_detects_omitted_files() {
    let source = source_fixture();
    let local = ScenarioTempDir::create().unwrap();
    let shared = ScenarioTempDir::create().unwrap();
    let fixture = local.path().join("bound");
    fs::rename(source.path(), &fixture).unwrap();
    fs::write(fixture.join("optional.bin"), b"must be inventoried").unwrap();

    let complete = identify_fixture_source(
        "bound",
        FixtureSourceKind::Local,
        local.path(),
        shared.path(),
    )
    .unwrap();
    fs::remove_file(fixture.join("optional.bin")).unwrap();
    let omitted = identify_fixture_source(
        "bound",
        FixtureSourceKind::Local,
        local.path(),
        shared.path(),
    )
    .unwrap();

    assert_ne!(omitted.content_digest, complete.content_digest);
    assert_eq!(omitted.files.len() + 1, complete.files.len());
}

#[test]
fn fixture_authority_is_explicit_and_never_falls_back_or_shadows() {
    let local = ScenarioTempDir::create().unwrap();
    let shared = ScenarioTempDir::create().unwrap();
    let local_project = local.path().join("same-name");
    let shared_project = shared.path().join("same-name");
    fs::create_dir(&local_project).unwrap();
    fs::create_dir(&shared_project).unwrap();
    fs::write(
        local_project.join("acacia.toml"),
        b"[project]\nname = \"local\"\n",
    )
    .unwrap();
    fs::write(
        shared_project.join("acacia.toml"),
        b"[project]\nname = \"shared\"\n",
    )
    .unwrap();

    let local_identity = identify_fixture_source(
        "same-name",
        FixtureSourceKind::Local,
        local.path(),
        shared.path(),
    )
    .unwrap();
    let shared_identity = identify_fixture_source(
        "same-name",
        FixtureSourceKind::Shared,
        local.path(),
        shared.path(),
    )
    .unwrap();
    assert_eq!(local_identity.source_kind, FixtureSourceKind::Local);
    assert_eq!(shared_identity.source_kind, FixtureSourceKind::Shared);
    assert_eq!(
        local_identity.files[0].contents,
        b"[project]\nname = \"local\"\n"
    );
    assert_eq!(
        shared_identity.files[0].contents,
        b"[project]\nname = \"shared\"\n"
    );

    fs::remove_dir_all(local_project).unwrap();
    let error = identify_fixture_source(
        "same-name",
        FixtureSourceKind::Local,
        local.path(),
        shared.path(),
    )
    .expect_err("a shared sample must not substitute for a missing local fixture");
    assert!(error.to_string().contains("fixture project root"));
}

#[cfg(unix)]
#[test]
fn fixture_identity_and_isolation_reject_permission_only_drift() {
    use std::os::unix::fs::PermissionsExt as _;

    let source = source_fixture();
    let local = ScenarioTempDir::create().unwrap();
    let shared = ScenarioTempDir::create().unwrap();
    let fixture = local.path().join("bound");
    fs::rename(source.path(), &fixture).unwrap();
    let before = identify_fixture_source(
        "bound",
        FixtureSourceKind::Local,
        local.path(),
        shared.path(),
    )
    .unwrap();
    let file = fixture.join("assets/data.bin");
    let original_bytes = fs::read(&file).unwrap();
    let mut permissions = fs::metadata(&file).unwrap().permissions();
    permissions.set_mode(0o751);
    fs::set_permissions(&file, permissions).unwrap();

    let after = identify_fixture_source(
        "bound",
        FixtureSourceKind::Local,
        local.path(),
        shared.path(),
    )
    .unwrap();
    assert_eq!(fs::read(&file).unwrap(), original_bytes);
    assert_ne!(
        after.files[1].permission_mode,
        before.files[1].permission_mode
    );
    assert_ne!(after.content_digest, before.content_digest);
    let error = FixtureWorkspace::copy_from_identity(&before)
        .expect_err("permission-only drift must invalidate a captured identity");
    assert!(
        error
            .to_string()
            .contains("does not match its resolved source identity")
    );
}

#[test]
fn isolated_fixture_must_match_the_pre_run_identity() {
    let source = source_fixture();
    let local = ScenarioTempDir::create().unwrap();
    let shared = ScenarioTempDir::create().unwrap();
    let fixture = local.path().join("bound");
    fs::rename(source.path(), &fixture).unwrap();
    let identity = identify_fixture_source(
        "bound",
        FixtureSourceKind::Local,
        local.path(),
        shared.path(),
    )
    .unwrap();

    let matching = FixtureWorkspace::copy_from_identity(&identity).unwrap();
    assert_eq!(
        fs::read(matching.working_root().join("assets/data.bin")).unwrap(),
        identity.files[1].contents
    );
    drop(matching);

    fs::write(fixture.join("assets/data.bin"), [0, 1, 9, 0xff, 0x7f]).unwrap();
    let error = FixtureWorkspace::copy_from_identity(&identity)
        .expect_err("same-length source mutation must not reach the scenario");
    assert!(
        error
            .to_string()
            .contains("does not match its resolved source identity")
    );
}

#[cfg(unix)]
#[test]
fn fixture_identity_rejects_symlink_entries() {
    use std::os::unix::fs::symlink;

    let source = source_fixture();
    let local = ScenarioTempDir::create().unwrap();
    let shared = ScenarioTempDir::create().unwrap();
    let fixture = local.path().join("bound");
    fs::rename(source.path(), &fixture).unwrap();
    symlink(
        fixture.join("assets/data.bin"),
        fixture.join("assets/data-link.bin"),
    )
    .unwrap();

    let error = identify_fixture_source(
        "bound",
        FixtureSourceKind::Local,
        local.path(),
        shared.path(),
    )
    .unwrap_err();
    assert!(error.to_string().contains("symbolic link"));
}
