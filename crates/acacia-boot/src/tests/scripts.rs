use alloc::string::ToString;
use alloc::vec::Vec;

use acacia_app::{App, Time};
use {acacia_script_fields::PendingScriptFields, acacia_scripting_core::NativeScriptClaims};

use crate::{AttachFailures, native_data_registry, native_script_registry, route_pending_scripts, wire_scripts};

use super::fixtures::SCRIPT_NAME;

#[test]
fn wire_scripts_installs_registries_and_claims() {
    let mut app = App::new();
    wire_scripts(&mut app).expect("linked scripts should wire");

    assert_eq!(native_script_registry(&app).expect("script registry").len(), 2);
    assert_eq!(native_data_registry(&app).expect("data registry").len(), 1);
    assert_eq!(app.world.resource::<NativeScriptClaims>().len(), 2);
    assert!(app.world.get_resource::<Time>().is_some());
}

#[test]
fn route_pending_scripts_reports_unknown_script_names() {
    let mut app = App::new();
    wire_scripts(&mut app).expect("linked scripts should wire");
    PendingScriptFields::register(&mut app.world);
    let entity = app.world.spawn();
    let mut pending = PendingScriptFields::default();
    pending.insert_authored_fields("missing::Script".to_string(), Vec::new());
    app.world.add_component(entity, pending);

    route_pending_scripts(&mut app.world);

    let failures = app.world.resource::<AttachFailures>();
    assert_eq!(failures.0.len(), 1);
    assert!(failures.0[0].contains("missing::Script"));
    assert!(!failures.0[0].contains(SCRIPT_NAME));
}

#[test]
fn unrendered_frame_delivers_suspend_signal_once_to_boot_scripts() {
    use core::time::Duration;

    use acacia_app::ApplicationLifecycle;
    use acacia_ecs::FrameExecution;

    use super::fixtures::{counter, scripted_image};
    use crate::Host;

    let image = scripted_image();
    let mut host = Host::boot(&image, [9; 16]).expect("host should boot");
    host.tick(Duration::from_millis(16)).expect("initial tick should run");
    assert_eq!(counter(&host).suspended, 0);

    host.app_mut()
        .world
        .resource_mut::<ApplicationLifecycle>()
        .set_suspended(true);
    host.app_mut().run_frame(FrameExecution::UpdateOnly);
    assert_eq!(counter(&host).suspended, 0);

    host.app_mut().end_unrendered_frame();
    assert_eq!(
        counter(&host).suspended,
        1,
        "suspend must reach no_std host scripts on the unrendered frame"
    );

    host.tick(Duration::from_millis(16))
        .expect("next rendered tick should run");
    assert_eq!(
        counter(&host).suspended,
        1,
        "the next rendered frame must not deliver suspend a second time"
    );
    host.shutdown().expect("host should shut down");
}
