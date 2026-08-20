use super::*;

#[test]
fn pbr_plugin_builds() {
    let mut app = App::new();
    app.add_plugin(PbrPlugin);
}
