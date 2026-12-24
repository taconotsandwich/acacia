use std::sync::{Mutex, MutexGuard};

use acacia_app::{AppExit, MinimalPlugins};
use acacia_ecs::Name;
use acacia_script_fields::PendingScriptFields;
use acacia_script_rs::script::{OnApplicationQuit, OnDestroy, OnDisable, OnEnable, ScriptCtx, Update, script};

use super::{author, fixture_app, run_native_boot_attach, wire_native_rust_scripts};

static TRACE: Mutex<Vec<(&'static str, u32)>> = Mutex::new(Vec::new());

#[script]
#[derive(Clone, Default)]
struct ShutdownProbe {
    state: u32,
}

impl OnEnable for ShutdownProbe {
    fn on_enable(&mut self, _: &mut ScriptCtx<'_>) {
        self.state += 1;
    }
}

impl Update for ShutdownProbe {
    fn update(&mut self, _: &mut ScriptCtx<'_>) {
        self.state += 10;
    }
}

impl OnApplicationQuit for ShutdownProbe {
    fn on_application_quit(&mut self, cx: &mut ScriptCtx<'_>) {
        assert!(cx.is_alive(cx.entity()));
        cx.get_mut::<Name>().unwrap().0 = "quit while live".to_owned();
        TRACE.lock().unwrap().push(("quit", self.state));
        self.state += 100;
    }
}

impl OnDisable for ShutdownProbe {
    fn on_disable(&mut self, cx: &mut ScriptCtx<'_>) {
        assert_eq!(cx.get::<Name>().unwrap().0, "quit while live");
        TRACE.lock().unwrap().push(("disable", self.state));
        self.state += 1000;
    }
}

impl OnDestroy for ShutdownProbe {
    fn on_destroy(&mut self, cx: &mut ScriptCtx<'_>) {
        assert!(cx.is_alive(cx.entity()));
        assert_eq!(cx.get::<Name>().unwrap().0, "quit while live");
        TRACE.lock().unwrap().push(("destroy", self.state));
        cx.get_mut::<Name>().unwrap().0 = "destroyed while live".to_owned();
    }
}

fn fixture_lock() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    let guard = LOCK.lock().unwrap_or_else(|error| error.into_inner());
    TRACE.lock().unwrap().clear();
    guard
}

#[test]
fn app_shutdown_delivers_quit_then_native_teardown_once_with_the_world_alive() {
    let _guard = fixture_lock();
    let mut app = fixture_app();
    app.add_plugins(MinimalPlugins);
    wire_native_rust_scripts(&mut app).unwrap();
    PendingScriptFields::register(&mut app.world);
    app.world.register_component::<Name>("Name");
    let entity = author(&mut app, "acacia_runtime::ShutdownProbe", &[]);
    app.world.add_component(entity, Name("live".to_owned()));
    run_native_boot_attach(&mut app).unwrap();
    app.run_once();
    app.shutdown().unwrap();

    assert_eq!(
        *TRACE.lock().unwrap(),
        [("quit", 11), ("disable", 111), ("destroy", 1111)]
    );
    assert!(
        app.world.is_alive(entity),
        "native shutdown must retain mixed-language entities"
    );
    assert_eq!(
        app.world.get_component::<Name>(entity).unwrap().0,
        "destroyed while live"
    );
    let registry = super::super::native_script_registry(&app).unwrap();
    let column = registry
        .iter()
        .find(|entry| entry.name().as_str() == "acacia_runtime::ShutdownProbe")
        .unwrap()
        .component_type_id()
        .unwrap();
    assert!(!app.world.has_component_by_id(entity, column));
    app.shutdown().unwrap();
    app.world.despawn(entity);
    assert_eq!(TRACE.lock().unwrap().len(), 3);
}

#[test]
fn shutdown_does_not_repeat_a_quit_already_delivered_by_the_frame_schedule() {
    let _guard = fixture_lock();
    let mut app = fixture_app();
    app.add_plugins(MinimalPlugins);
    wire_native_rust_scripts(&mut app).unwrap();
    PendingScriptFields::register(&mut app.world);
    app.world.register_component::<Name>("Name");
    let entity = author(&mut app, "acacia_runtime::ShutdownProbe", &[]);
    app.world.add_component(entity, Name("live".to_owned()));
    run_native_boot_attach(&mut app).unwrap();
    app.world.resource::<AppExit>().request();
    app.run_once();
    assert_eq!(*TRACE.lock().unwrap(), [("quit", 11)]);
    app.shutdown().unwrap();
    assert_eq!(
        *TRACE.lock().unwrap(),
        [("quit", 11), ("disable", 111), ("destroy", 1111)]
    );
}

#[cfg(feature = "acacia-input")]
#[test]
fn shutdown_ends_the_input_the_rust_scripts_claimed_and_keeps_a_csharp_sessions() {
    use acacia_input::engine::InputState;

    let _guard = fixture_lock();
    let mut app = fixture_app();
    app.add_plugins(MinimalPlugins);
    wire_native_rust_scripts(&mut app).unwrap();
    let mut state = InputState::new();
    let managed = state
        .begin_text_session(1, acacia_input::TextInputOptions::default())
        .unwrap();
    let mut input = state.into_input();
    let session = input
        .begin_text_input(acacia_input::TextInputOptions::default())
        .unwrap();
    app.world.insert_resource(input);
    app.shutdown().unwrap();

    let input = app.world.resource::<acacia_input::Input>();
    assert!(!session.is_active(&input), "the Rust scripts' session ended");
    assert!(InputState::of(&input).text_session_is_open(managed));
}
