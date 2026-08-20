use super::*;

#[test]
fn plugin_is_inert_until_start() {
    let mut app = App::new();
    app.add_plugin(HttpPlugin::new());
    let server = app.world.resource::<HttpServer>();
    assert_eq!(server.status().state, HttpServerState::Stopped);
}
