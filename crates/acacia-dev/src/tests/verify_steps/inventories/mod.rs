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
fn reads_the_names_a_row_keys() {
    let sections = sections(concat!(
        "acacia-passed-inventory-v2\n",
        "fast.dev-tests\tacacia-dev\tlib\t\tverify::tests::alpha\n",
        "fast.dev-tests\tacacia-dev\tlib\t\tverify::tests::beta\n",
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
        "acacia-passed-inventory-v2\n",
        "fast.dev-tests\tacacia-dev\tdoc-tests:acacia-dev\t\t\n",
    ))
    .expect("an empty suite parses");
    assert_eq!(sections.len(), 1);
    assert!(sections[0].names.is_empty());
}

#[test]
fn accepts_a_dotnet_project_row() {
    let sections = sections(concat!(
        "acacia-passed-inventory-v2\n",
        "fast.dotnet-engine-tests\tAcacia.Engine.Tests\tdotnet\t\tAcacia.Engine.Tests.ContractTests.ProvesBehavior\n",
    ))
    .expect("dotnet project inventory rows parse");
    assert_eq!(sections.len(), 1);
    assert_eq!(sections[0].key.package, "Acacia.Engine.Tests");
    assert_eq!(sections[0].key.target_key, DOTNET_TARGET_KEY);
}

#[test]
fn separates_hosts_that_run_different_tests() {
    let sections = sections(concat!(
        "acacia-passed-inventory-v2\n",
        "fast.dev-tests\tacacia-dev\tlib\taarch64-apple-darwin\tverify::tests::alpha\n",
        "fast.dev-tests\tacacia-dev\tlib\taarch64-apple-darwin\tverify::tests::metal\n",
        "fast.dev-tests\tacacia-dev\tlib\tx86_64-unknown-linux-gnu\tverify::tests::alpha\n",
    ))
    .expect("host-keyed rows parse");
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
    let error = sections("fast.dev-tests\tacacia-dev\tlib\t\tverify::tests::alpha\n")
        .expect_err("banner is required");
    assert!(error.contains("banner"), "{error}");
}

#[test]
fn rejects_a_missing_trailing_newline() {
    let error = sections("acacia-passed-inventory-v2").expect_err("trailing newline is required");
    assert!(error.contains("one newline"), "{error}");
}

/// A union merge appends each side's rows where it finds them, so the file it
/// leaves behind is not sorted. Every row carries its own key, so that costs
/// nothing: the rows still say exactly what they said before.
#[test]
fn normalizes_rows_a_merge_left_out_of_order() {
    let sections = sections(concat!(
        "acacia-passed-inventory-v2\n",
        "fast.dev-tests\tacacia-dev\tlib\t\tverify::tests::beta\n",
        "fast.dev-tests\tacacia-build\tlib\t\tbuild::tests::gamma\n",
        "fast.dev-tests\tacacia-dev\tlib\t\tverify::tests::alpha\n",
    ))
    .expect("unsorted rows parse");
    assert_eq!(sections.len(), 2);
    assert_eq!(sections[0].key.package, "acacia-build");
    assert_eq!(sections[1].key.package, "acacia-dev");
    assert_eq!(
        sections[1].names,
        vec!["verify::tests::alpha", "verify::tests::beta"]
    );
}

/// Both sides recording the same test is the ordinary case, not a fault.
#[test]
fn folds_a_row_both_sides_recorded() {
    let sections = sections(concat!(
        "acacia-passed-inventory-v2\n",
        "fast.dev-tests\tacacia-dev\tlib\t\tverify::tests::alpha\n",
        "fast.dev-tests\tacacia-dev\tlib\t\tverify::tests::alpha\n",
    ))
    .expect("a repeated row parses");
    assert_eq!(sections[0].names, vec!["verify::tests::alpha"]);
}

/// The whole point of keying every row: git can take the union of two
/// recordings without knowing anything about the format.
#[test]
fn a_union_merge_of_two_recordings_reads_as_their_union() {
    let ours = "fast.dev-tests\tacacia-dev\tlib\t\tverify::tests::alpha\n";
    let theirs = "fast.dev-tests\tacacia-dev\tlib\t\tverify::tests::beta\n";
    let shared = "fast.dev-tests\tacacia-dev\tlib\t\tverify::tests::shared\n";
    let merged = format!("acacia-passed-inventory-v2\n{shared}{ours}{shared}{theirs}");
    let shard = parse(STEP_BATCH, &merged).expect("a union merge parses");
    assert_eq!(
        shard[&key("fast.dev-tests", "lib", None)],
        vec![
            "verify::tests::alpha",
            "verify::tests::beta",
            "verify::tests::shared"
        ]
    );
    assert_eq!(
        render(STEP_BATCH, &shard).expect("the union renders"),
        format!("acacia-passed-inventory-v2\n{ours}{theirs}{shared}"),
        "recording after a merge writes the file back sorted"
    );
}

#[test]
fn rejects_a_row_that_is_missing_fields() {
    let error = sections(concat!(
        "acacia-passed-inventory-v2\n",
        "fast.dev-tests\tacacia-dev\tlib\n",
    ))
    .expect_err("a row names a step, package, target, host and test");
    assert!(error.contains("must name a step"), "{error}");
}

#[test]
fn rejects_an_unknown_host() {
    let error = sections(concat!(
        "acacia-passed-inventory-v2\n",
        "fast.dev-tests\tacacia-dev\tlib\tx86_64-apple-darwin\tverify::tests::alpha\n",
    ))
    .expect_err("hosts are a closed set");
    assert!(error.contains("unknown host"), "{error}");
}

#[test]
fn rejects_an_invalid_target() {
    let error = sections(concat!(
        "acacia-passed-inventory-v2\n",
        "fast.dev-tests\tacacia-dev\texample:demo\t\tverify::tests::alpha\n",
    ))
    .expect_err("target kinds are a closed set");
    assert!(error.contains("invalid target"), "{error}");
}

#[test]
fn rejects_a_row_belonging_to_another_shard() {
    let error = parse_shard(
        "e10",
        concat!(
            "acacia-passed-inventory-v2\n",
            "breadth.e11.acacia-import\tacacia-import\tlib\t\timport::tests::alpha\n",
        ),
    )
    .expect_err("a breadth shard owns only its own batch");
    assert!(error.contains("belongs to another shard"), "{error}");

    let error = sections(concat!(
        "acacia-passed-inventory-v2\n",
        "breadth.e10.acacia-import\tacacia-import\tlib\t\timport::tests::alpha\n",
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
        "acacia-passed-inventory-v2\n",
        "fast.dev-tests\tacacia-dev\tbin:acacia-dev\taarch64-apple-darwin\tverify::tests::metal\n",
        "fast.dev-tests\tacacia-dev\tbin:acacia-dev\tx86_64-unknown-linux-gnu\t\n",
        "fast.dev-tests\tacacia-dev\tlib\t\tverify::tests::alpha\n",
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

    let control = Shard::from([(
        key("fast.dev-tests", "lib", None),
        vec!["verify::tests::\u{7}".to_owned()],
    )]);
    let error = render(STEP_BATCH, &control).expect_err("a control character is not a test name");
    assert!(error.contains("invalid test name"), "{error}");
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
