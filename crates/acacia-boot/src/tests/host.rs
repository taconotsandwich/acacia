use alloc::string::ToString;
use alloc::vec;
use core::time::Duration;

use acacia_app::{AppExit, RenderLayerSettings};
use acacia_binary::{Table, Value};

use crate::{BootError, Host, TickError, TickStatus, run_headless_once};

use super::fixtures::{
    COMBAT_READER_SCRIPT_NAME, boot_combat_observed, content_image, counter, empty_image, node_bytes,
    reset_boot_combat_observed, runtime_manifest, scripted_image,
};

const SEED: [u8; 16] = [7; 16];

#[test]
fn boot_ticks_and_shuts_down() {
    fn assert_send<T: Send>() {}
    assert_send::<Host>();

    let image = scripted_image();
    let mut host = Host::boot(&image, SEED).expect("host should boot");
    for _ in 0..3 {
        assert_eq!(
            host.tick(Duration::from_millis(16)).expect("tick should run"),
            TickStatus::Running
        );
    }
    assert_eq!(counter(&host).ticks, 3);
    host.shutdown().expect("host should shut down");
}

#[test]
fn host_time_is_fed_by_tick_delta() {
    let image = scripted_image();
    let mut host = Host::boot(&image, SEED).expect("host should boot");
    host.tick(Duration::from_millis(25)).expect("tick should run");

    let counter = counter(&host);
    assert!((counter.last_delta - 0.025).abs() < f32::EPSILON);
    assert!((counter.elapsed - 0.025).abs() < f64::EPSILON);
    host.shutdown().expect("host should shut down");
}

#[test]
fn tick_reports_exit_request_then_errors() {
    let image = empty_image();
    let mut host = Host::boot(&image, SEED).expect("host should boot");
    host.app().world.resource::<AppExit>().request_with_code(23);

    assert_eq!(
        host.tick(Duration::ZERO).expect("first exit tick should run"),
        TickStatus::Exit(23)
    );
    assert_eq!(host.tick(Duration::ZERO), Err(TickError::Exited(23)));
    host.shutdown().expect("host should shut down");
}

#[test]
fn run_headless_once_returns_exit_code() {
    let image = empty_image();
    assert_eq!(run_headless_once(&image, SEED).expect("headless run should succeed"), 0);
}

#[test]
fn boot_fails_on_bad_image_magic() {
    assert!(matches!(Host::boot(b"not an image", SEED), Err(BootError::Image(_))));
}

#[test]
fn boot_applies_project_settings() {
    let _scratch = tempfile::tempdir().expect("test scratch directory should be available");
    let path = "settings/project/render_layers.acaciadata";
    let mut layers = Table::new();
    layers.insert("layer_names".to_string(), Value::String("Gameplay,UI".to_string()));
    let image = content_image(runtime_manifest(vec![path.to_string()], None), &[(path, layers)], None);

    let host = Host::boot(&image, SEED).expect("host should boot");
    assert_eq!(
        host.app().world.resource::<RenderLayerSettings>().layer_names(),
        "Gameplay,UI,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,"
    );
    host.shutdown().expect("host should shut down");
}

#[test]
fn boot_loads_project_owned_rust_settings_before_awake() {
    reset_boot_combat_observed();
    let path = "settings/project/boot_combat.acaciadata";
    let mut table = Table::new();
    table.insert(
        "type".to_string(),
        Value::String(concat!(env!("CARGO_CRATE_NAME"), "::BootCombatSettings").to_string()),
    );
    table.insert("max_combo".to_string(), Value::Integer(7));
    let startup_path = "nodes/startup.node.bin";
    let startup_node = node_bytes(Some(COMBAT_READER_SCRIPT_NAME));
    let image = content_image(
        runtime_manifest(vec![path.to_string()], Some(startup_path)),
        &[(path, table)],
        Some((startup_path, startup_node)),
    );

    let host = Host::boot(&image, SEED).expect("host should boot with Rust-claimed project settings");
    assert_eq!(
        boot_combat_observed(),
        7,
        "Rust Awake should read staged settings/project/boot_combat.acaciadata"
    );
    host.shutdown().expect("host should shut down");
}

#[test]
fn boot_accepts_omitted_type_and_rejects_wrong_type_or_unknown_field_for_rust_settings() {
    reset_boot_combat_observed();
    let path = "settings/project/boot_combat.acaciadata";
    let mut omitted_type = Table::new();
    omitted_type.insert("max_combo".to_string(), Value::Integer(11));
    let startup_path = "nodes/startup.node.bin";
    let image = content_image(
        runtime_manifest(vec![path.to_string()], Some(startup_path)),
        &[(path, omitted_type)],
        Some((startup_path, node_bytes(Some(COMBAT_READER_SCRIPT_NAME)))),
    );
    let host = Host::boot(&image, SEED).expect("missing type header must be allowed");
    assert_eq!(boot_combat_observed(), 11);
    host.shutdown().expect("host should shut down");

    let mut wrong_type = Table::new();
    wrong_type.insert("type".to_string(), Value::String("WrongSettings".to_string()));
    wrong_type.insert("max_combo".to_string(), Value::Integer(5));
    let image = content_image(
        runtime_manifest(vec![path.to_string()], None),
        &[(path, wrong_type)],
        None,
    );
    let error = match Host::boot(&image, SEED) {
        Ok(_) => panic!("wrong type header must fail boot for Rust-only claim"),
        Err(error) => error.to_string(),
    };
    assert!(error.contains(path), "got: {error}");
    assert!(error.contains("WrongSettings"), "got: {error}");

    let mut unknown_field = Table::new();
    unknown_field.insert("max_combo".to_string(), Value::Integer(5));
    unknown_field.insert("bogus_field".to_string(), Value::Integer(99));
    let image = content_image(
        runtime_manifest(vec![path.to_string()], None),
        &[(path, unknown_field)],
        None,
    );
    let error = match Host::boot(&image, SEED) {
        Ok(_) => panic!("unknown field must fail boot for Rust-only claim"),
        Err(error) => error.to_string(),
    };
    assert!(error.contains(path), "got: {error}");
    assert!(error.contains("bogus_field"), "got: {error}");
}

#[test]
fn boot_refuses_unclaimed_project_settings_file() {
    let path = "settings/project/unclaimed_typo.acaciadata";
    let mut table = Table::new();
    table.insert("value".to_string(), Value::Integer(1));
    let image = content_image(runtime_manifest(vec![path.to_string()], None), &[(path, table)], None);

    let error = match Host::boot(&image, SEED) {
        Ok(_) => panic!("unclaimed project settings file must fail boot"),
        Err(error) => error,
    };
    let message = error.to_string();
    assert!(message.contains("unclaimed_typo"), "got: {message}");
    assert!(message.contains(path), "got: {message}");
    assert!(
        message.contains("no engine package and no script type reads it"),
        "got: {message}"
    );
}

#[test]
fn host_shutdown_returns_app_shutdown_error_and_run_error_exposes_it_as_source() {
    use core::error::Error as _;

    let image = empty_image();
    let mut host = Host::boot(&image, SEED).expect("host should boot");
    host.app_mut().add_shutdown_hook("failing-hook", |_| Err("boom".into()));
    let shutdown_error: acacia_app::ShutdownError = host.shutdown().unwrap_err();
    assert_eq!(shutdown_error.len(), 1);

    let run_error = crate::RunError::from(shutdown_error.clone());
    assert!(run_error.to_string().contains("host shutdown failed:"));
    assert_eq!(
        run_error
            .source()
            .and_then(|s| s.downcast_ref::<acacia_app::ShutdownError>()),
        Some(&shutdown_error)
    );
}
