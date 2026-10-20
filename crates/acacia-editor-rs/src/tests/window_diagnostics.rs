#[test]
fn unsupported_window_state_field_shape_is_a_compile_error() {
    trybuild::TestCases::new().compile_fail("tests/fixtures/window_unsupported_state.rs");
}
