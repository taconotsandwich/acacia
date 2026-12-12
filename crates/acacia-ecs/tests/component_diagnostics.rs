#[test]
fn component_diagnostics() {
    let cases = trybuild::TestCases::new();
    cases.pass("tests/fixtures/component/pass/clone_declarations.rs");
    cases.compile_fail("tests/fixtures/component/fail/copy_without_clone.rs");
    cases.compile_fail("tests/fixtures/component/fail/entities_on_a_component_not_copied.rs");
    cases.compile_fail("tests/fixtures/component/fail/hand_written_without_clone_declaration.rs");
    cases.compile_fail("tests/fixtures/component/fail/mapping_copy_without_map_entities.rs");
    cases.compile_fail("tests/fixtures/component/fail/unmarked_entity_field.rs");
}
