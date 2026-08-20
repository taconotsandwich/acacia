
use super::*;

fn sections(source: &str) -> Result<Vec<Section>, String> {
    parse_shard(STEP_BATCH, source)
}

fn key(step_id: &str, target_key: &str, host: Option<&str>) -> InventoryKey {
    InventoryKey {
        step_id: step_id.to_owned(),
        package: "acacia-dev".to_owned(),
        target_key: target_key.to_owned(),
        host: host.map(str::to_owned),
    }
}

#[test]
fn checked_in_inventories_parse() {
    validate().expect("checked-in passed inventories must be valid");
}

#[test]
fn reads_names_under_their_section() {
    let sections = sections(concat!(
        "acacia-passed-inventory-v1\n",
        "# fast.dev-tests\tacacia-dev\tlib\n",
        "verify::tests::alpha\n",
        "verify::tests::beta\n",
    ))
    .expect("canonical shard parses");
    assert_eq!(sections.len(), 1);
    assert_eq!(sections[0].key.step_id, "fast.dev-tests");
    assert_eq!(sections[0].key.package, "acacia-dev");
    assert_eq!(sections[0].key.target_key, "lib");
    assert_eq!(sections[0].key.host, None);
    assert_eq!(
        sections[0].names,
        vec!["verify::tests::alpha", "verify::tests::beta"]
    );
}

#[test]
fn keeps_an_empty_suite_declared() {
    let sections = sections(concat!(
        "acacia-passed-inventory-v1\n",
        "# fast.dev-tests\tacacia-dev\tdoc-tests:acacia-dev\n",
    ))
    .expect("an empty section parses");
    assert_eq!(sections.len(), 1);
    assert!(sections[0].names.is_empty());
}

#[test]
fn accepts_a_dotnet_project_section() {
    let sections = sections(concat!(
        "acacia-passed-inventory-v1\n",
        "# fast.dotnet-engine-tests\tAcacia.Engine.Tests\tdotnet\n",
        "Acacia.Engine.Tests.ContractTests.ProvesBehavior\n",
    ))
    .expect("dotnet project inventory sections parse");
    assert_eq!(sections.len(), 1);
    assert_eq!(sections[0].key.package, "Acacia.Engine.Tests");
    assert_eq!(sections[0].key.target_key, DOTNET_TARGET_KEY);
}

#[test]
fn separates_hosts_that_run_different_tests() {
    let sections = sections(concat!(
        "acacia-passed-inventory-v1\n",
        "# fast.dev-tests\tacacia-dev\tlib\taarch64-apple-darwin\n",
        "verify::tests::alpha\n",
        "verify::tests::metal\n",
        "# fast.dev-tests\tacacia-dev\tlib\tx86_64-unknown-linux-gnu\n",
        "verify::tests::alpha\n",
    ))
    .expect("host-suffixed sections parse");
    assert_eq!(sections.len(), 2);
    assert_eq!(
        sections[0].key.host.as_deref(),
        Some("aarch64-apple-darwin")
    );
    assert_eq!(sections[0].names.len(), 2);
    assert_eq!(
        sections[1].key.host.as_deref(),
        Some("x86_64-unknown-linux-gnu")
    );
    assert_eq!(sections[1].names.len(), 1);
}

#[test]
fn rejects_a_missing_banner() {
    let error = sections("# fast.dev-tests\tacacia-dev\tlib\n").expect_err("banner is required");
    assert!(error.contains("banner"), "{error}");
}

#[test]
fn rejects_a_missing_trailing_newline() {
    let error = sections("acacia-passed-inventory-v1").expect_err("trailing newline is required");
    assert!(error.contains("one newline"), "{error}");
}

#[test]
fn rejects_unsorted_names() {
    let error = sections(concat!(
        "acacia-passed-inventory-v1\n",
        "# fast.dev-tests\tacacia-dev\tlib\n",
        "verify::tests::beta\n",
        "verify::tests::alpha\n",
    ))
    .expect_err("names must be sorted");
    assert!(error.contains("strictly sorted"), "{error}");
}

#[test]
fn rejects_a_repeated_name() {
    let error = sections(concat!(
        "acacia-passed-inventory-v1\n",
        "# fast.dev-tests\tacacia-dev\tlib\n",
        "verify::tests::alpha\n",
        "verify::tests::alpha\n",
    ))
    .expect_err("names must be unique");
    assert!(error.contains("strictly sorted"), "{error}");
}

#[test]
fn rejects_unsorted_sections() {
    let error = sections(concat!(
        "acacia-passed-inventory-v1\n",
        "# fast.dev-tests\tacacia-dev\tlib\n",
        "# fast.dev-tests\tacacia-build\tlib\n",
    ))
    .expect_err("sections must be sorted");
    assert!(error.contains("strictly sorted"), "{error}");
}

#[test]
fn rejects_a_name_outside_any_section() {
    let error = sections(concat!(
        "acacia-passed-inventory-v1\n",
        "verify::tests::alpha\n",
    ))
    .expect_err("a name needs a section");
    assert!(error.contains("before any section header"), "{error}");
}

#[test]
fn rejects_an_unknown_host() {
    let error = sections(concat!(
        "acacia-passed-inventory-v1\n",
        "# fast.dev-tests\tacacia-dev\tlib\tx86_64-apple-darwin\n",
    ))
    .expect_err("hosts are a closed set");
    assert!(error.contains("unknown host"), "{error}");
}

#[test]
fn rejects_an_invalid_target() {
    let error = sections(concat!(
        "acacia-passed-inventory-v1\n",
        "# fast.dev-tests\tacacia-dev\texample:demo\n",
    ))
    .expect_err("target kinds are a closed set");
    assert!(error.contains("invalid target"), "{error}");
}

#[test]
fn rejects_a_section_belonging_to_another_shard() {
    let error = parse_shard(
        "e10",
        concat!(
            "acacia-passed-inventory-v1\n",
            "# breadth.e11.acacia-import\tacacia-import\tlib\n",
        ),
    )
    .expect_err("a breadth shard owns only its own batch");
    assert!(error.contains("belongs to another shard"), "{error}");

    let error = sections(concat!(
        "acacia-passed-inventory-v1\n",
        "# breadth.e10.acacia-import\tacacia-import\tlib\n",
    ))
    .expect_err("breadth steps never live in the step shard");
    assert!(error.contains("belongs to another shard"), "{error}");
}

#[test]
fn rejects_mixing_host_independent_and_per_host_records() {
    let index = Shard::from([
        (key("fast.dev-tests", "lib", None), Vec::new()),
        (
            key("fast.dev-tests", "lib", Some("aarch64-apple-darwin")),
            Vec::new(),
        ),
    ]);
    let error = validate_host_groups(&index).expect_err("a suite picks one form or the other");
    assert!(error.contains("mixes a host-independent"), "{error}");
}

#[test]
fn renders_the_text_a_shard_was_parsed_from() {
    let source = concat!(
        "acacia-passed-inventory-v1\n",
        "# fast.dev-tests\tacacia-dev\tbin:acacia-dev\taarch64-apple-darwin\n",
        "verify::tests::metal\n",
        "# fast.dev-tests\tacacia-dev\tbin:acacia-dev\tx86_64-unknown-linux-gnu\n",
        "# fast.dev-tests\tacacia-dev\tlib\n",
        "verify::tests::alpha\n",
    );
    let shard = parse(STEP_BATCH, source).expect("shard parses");
    assert_eq!(
        render(STEP_BATCH, &shard).expect("shard renders"),
        source,
        "rendering must be the exact inverse of parsing"
    );
}

#[test]
fn refuses_to_render_a_shard_the_parser_would_reject() {
    let foreign = Shard::from([(key("breadth.e10.acacia-import", "lib", None), Vec::new())]);
    let error =
        render(STEP_BATCH, &foreign).expect_err("a shard cannot render another shard's step");
    assert!(error.contains("belongs to another shard"), "{error}");

    let mixed = Shard::from([(
        key("fast.dev-tests", "lib", None),
        vec!["verify::tests::beta".to_owned(), String::new()],
    )]);
    let error = render(STEP_BATCH, &mixed).expect_err("an empty name is not a test name");
    assert!(error.contains("must be nonempty"), "{error}");
}

#[test]
fn routes_every_step_to_the_shard_that_owns_it() {
    assert_eq!(shard_for("fast.dev-tests").unwrap(), STEP_BATCH);
    assert_eq!(shard_for("breadth.e10.acacia-import").unwrap(), "e10");
    assert_eq!(shard_for("breadth.e9.acacia-cli").unwrap(), "e9");
    let error = shard_for("breadth.e13.acacia-cli").expect_err("unknown batches have no shard");
    assert!(
        error.contains("belongs to no passed-inventory shard"),
        "{error}"
    );
    let error = shard_for("breadth.steps.acacia-cli").expect_err("`steps` is not a batch");
    assert!(
        error.contains("belongs to no passed-inventory shard"),
        "{error}"
    );
}
