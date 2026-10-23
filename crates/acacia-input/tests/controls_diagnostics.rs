#[test]
fn unknown_control_path_fails_to_compile() {
    trybuild::TestCases::new().compile_fail("tests/fixtures/controls/unknown_control_path.rs");
}
