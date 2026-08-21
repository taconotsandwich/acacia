#[test]
fn scripting_app_installs_recurring_pending_script_attach_pass() {
    let source = include_str!("../../full/app_stack.rs");
    assert!(source.contains("acacia_runtime::install_pending_script_attach_pass(&mut app)"));
}
