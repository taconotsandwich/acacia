use alloc::string::ToString;
use alloc::vec;
use core::time::Duration;

use acacia_app::{AppExit, LayerSettings};
use acacia_binary::{Table, Value};

use crate::{run_headless_once, BootError, Host, TickError, TickStatus};

use super::fixtures::{
    content_image, counter, empty_image, runtime_manifest, scripted_image, SCRIPT_MANIFEST,
};

const SEED: [u8; 16] = [7; 16];

#[test]
fn boot_ticks_and_shuts_down() {
    fn assert_send<T: Send>() {}
    assert_send::<Host>();

    let image = scripted_image();
    let mut host = Host::boot(&image, &SCRIPT_MANIFEST, SEED).expect("host should boot");
    for _ in 0..3 {
        assert_eq!(
            host.tick(Duration::from_millis(16))
                .expect("tick should run"),
            TickStatus::Running
        );
    }
    assert_eq!(counter(&host).ticks, 3);
    host.shutdown().expect("host should shut down");
}

#[test]
fn host_time_is_fed_by_tick_delta() {
    let image = scripted_image();
    let mut host = Host::boot(&image, &SCRIPT_MANIFEST, SEED).expect("host should boot");
    host.tick(Duration::from_millis(25))
        .expect("tick should run");

    let counter = counter(&host);
    assert!((counter.last_delta - 0.025).abs() < f32::EPSILON);
    assert!((counter.elapsed - 0.025).abs() < f64::EPSILON);
    host.shutdown().expect("host should shut down");
}

#[test]
fn tick_reports_exit_request_then_errors() {
    let image = empty_image();
    let mut host = Host::boot(&image, &acacia_script_rs::ScriptManifest::EMPTY, SEED)
        .expect("host should boot");
    host.app().world.resource::<AppExit>().request_with_code(23);

    assert_eq!(
        host.tick(Duration::ZERO)
            .expect("first exit tick should run"),
        TickStatus::Exit(23)
    );
    assert_eq!(host.tick(Duration::ZERO), Err(TickError::Exited(23)));
    host.shutdown().expect("host should shut down");
}

#[test]
fn run_headless_once_returns_exit_code() {
    let image = empty_image();
    assert_eq!(
        run_headless_once(&image, &acacia_script_rs::ScriptManifest::EMPTY, SEED)
            .expect("headless run should succeed"),
        0
    );
}

#[test]
fn boot_fails_on_bad_image_magic() {
    assert!(matches!(
        Host::boot(
            b"not an image",
            &acacia_script_rs::ScriptManifest::EMPTY,
            SEED
        ),
        Err(BootError::Image(_))
    ));
}

#[test]
fn boot_applies_project_settings() {
    let _scratch = tempfile::tempdir().expect("test scratch directory should be available");
    let path = "settings/project/layers.acaciadata";
    let mut layers = Table::new();
    layers.insert(
        "layer_names".to_string(),
        Value::String("Gameplay,UI".to_string()),
    );
    let image = content_image(
        runtime_manifest(vec![path.to_string()], None),
        &[(path, layers)],
        None,
    );

    let host = Host::boot(&image, &acacia_script_rs::ScriptManifest::EMPTY, SEED)
        .expect("host should boot");
    assert_eq!(
        host.app().world.resource::<LayerSettings>().layer_names,
        "Gameplay,UI,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,"
    );
    host.shutdown().expect("host should shut down");
}
