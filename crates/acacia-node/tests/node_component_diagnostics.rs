#[test]
fn node_component_diagnostics() {
    let cases = trybuild::TestCases::new();
    cases.pass("tests/fixtures/node_component/pass/repeated_expressions.rs");
    cases.compile_fail("tests/fixtures/node_component/fail/group_attribute.rs");
    cases.compile_fail("tests/fixtures/node_component/fail/group_default.rs");
    cases.compile_fail("tests/fixtures/node_component/fail/invalid_classification.rs");
    cases.compile_fail("tests/fixtures/node_component/fail/invalid_dimension.rs");
    cases.compile_fail("tests/fixtures/node_component/fail/invalid_role.rs");
    cases.compile_fail("tests/fixtures/node_component/fail/malformed_field.rs");
    cases.compile_fail("tests/fixtures/node_component/fail/missing_category.rs");
    cases.compile_fail("tests/fixtures/node_component/fail/missing_default.rs");
    cases.compile_fail("tests/fixtures/node_component/fail/missing_key.rs");
    cases.compile_fail("tests/fixtures/node_component/fail/skip_attribute.rs");
    cases.compile_fail("tests/fixtures/node_component/fail/skip_group.rs");
    cases.compile_fail("tests/fixtures/node_component/fail/unknown_field_option.rs");
    cases.compile_fail("tests/fixtures/node_component/fail/unknown_option.rs");
    cases.compile_fail("tests/fixtures/node_component/fail/unnamed_fields.rs");
    cases.compile_fail("tests/fixtures/node_component/fail/unsupported_field.rs");
}
