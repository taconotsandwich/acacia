#[test]
fn a_second_drawer_for_the_same_attribute_is_a_compile_error() {
    let cases = trybuild::TestCases::new();
    cases.pass("tests/fixtures/typed_field_drawer.rs");
    cases.compile_fail("tests/fixtures/duplicate_field_drawer.rs");
    cases.compile_fail("tests/fixtures/duplicate_typed_field_drawer.rs");
}
