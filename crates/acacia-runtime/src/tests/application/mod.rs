use super::*;

struct Service(usize);
impl Resource for Service {}

fn info() -> AppBootInfo {
    AppBootInfo {
        data_dir: std::env::temp_dir().join("application-plugin-test"),
        startup_world: None,
        startup_node_bin: None,
        engine_identity: crate::RuntimeConfig::default().engine_identity,
        engine_packages: vec!["acacia-core".to_owned()],
    }
}

#[test]
fn services_are_owned_by_each_application_and_installed_once() {
    let plugins = [ApplicationPlugin {
        name: "counter",
        install: |app, _| {
            assert!(app.world.get_resource::<Service>().is_none());
            app.add_resource(Service(0));
            Ok(())
        },
    }];
    let mut first = App::new();
    let mut second = App::new();
    install_plugins(&mut first, &info(), &plugins).unwrap();
    first.world.resource_mut::<Service>().0 = 7;
    install_plugins(&mut first, &info(), &plugins).unwrap();
    install_plugins(&mut second, &info(), &plugins).unwrap();
    assert_eq!(first.world.resource::<Service>().0, 7);
    assert_eq!(second.world.resource::<Service>().0, 0);
}

#[test]
fn failed_service_installation_stops_boot_with_its_cause() {
    let plugins = [ApplicationPlugin {
        name: "editor",
        install: |_, _| Err("project is already open".into()),
    }];
    let mut app = App::new();
    let error = install_plugins(&mut app, &info(), &plugins).unwrap_err();
    assert!(matches!(error, ApplicationPluginError::Install { name: "editor", .. }));
    assert!(error.to_string().contains("editor"));
    assert!(error.to_string().contains("project is already open"));
    assert!(std::error::Error::source(&error).is_some());
    assert!(app.world.get_resource::<InstalledApplicationPlugins>().is_none());
}
