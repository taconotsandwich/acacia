use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use acacia_app::engine::{LaunchKey, LaunchValuesState};
use acacia_ecs::{Resource, World};

use super::*;
use crate::launch::page_launch_values;

struct DropProbe(Arc<AtomicUsize>);

impl Resource for DropProbe {}

impl Drop for DropProbe {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

fn app_with_shutdown_probe(shutdowns: Arc<AtomicUsize>, drops: Arc<AtomicUsize>, failure: Option<&'static str>) -> App {
    let mut app = App::new();
    app.add_resource(DropProbe(drops));
    app.add_shutdown_hook("web-boot-test", move |_| {
        shutdowns.fetch_add(1, Ordering::SeqCst);
        match failure {
            Some(error) => Err(error.into()),
            None => Ok(()),
        }
    });
    app
}

fn publish(world: &mut World, key: &str) {
    world.resource_mut::<LaunchValues>().publish(key, "1").unwrap();
}

/// The published values no one has printed, which leaves none behind.
fn take_unprinted(app: &mut App) -> Vec<String> {
    LaunchValuesState::of_mut(&mut app.world.resource_mut::<LaunchValues>())
        .drain_published()
        .map(|published| published.key.to_string())
        .collect()
}

#[test]
fn a_web_app_holds_its_launch_values_before_the_boot_adds_a_plugin() {
    let mut values = LaunchValues::default();
    LaunchValuesState::of_mut(&mut values).set(LaunchKey::new("game.mode").unwrap(), "duel");

    let (mut app, mode) = boot_web_app(&[], values, true, |app| {
        Ok(app.world.resource::<LaunchValues>().get("game.mode").map(str::to_owned))
    })
    .unwrap();

    assert_eq!(mode.as_deref(), Some("duel"));
    assert_eq!(app.world.resource::<LaunchValues>().get("game.mode"), Some("duel"));
    app.shutdown().unwrap();
}

#[test]
fn a_web_app_has_the_packed_launch_values_under_those_of_the_page_address() {
    let packed =
        ["game.mode", "game.level", "game.hint"].map(|key| (LaunchKey::new(key).unwrap(), "packed".to_owned()));
    let values = page_launch_values("https://example.com/?game.level=page&game.hint=");

    let (mut app, seen) = boot_web_app(&packed, values, true, |app| {
        let values = app.world.resource::<LaunchValues>();
        Ok(["game.mode", "game.level", "game.hint"].map(|key| values.get(key).map(str::to_owned)))
    })
    .unwrap();

    assert_eq!(seen, ["packed", "page", ""].map(|value| Some(value.to_owned())));
    app.shutdown().unwrap();
}

/// What the boot registers publishes last in a frame and last in a shutdown,
/// so a value left over means the printing does not come after it.
#[test]
fn a_web_app_prints_what_it_published_in_the_frame_and_the_shutdown_unless_a_test_hosts_it() {
    for (prints_published, after_frame, after_shutdown) in
        [(true, &[][..], &[][..]), (false, &["test.frame"], &["test.shutdown"])]
    {
        let (mut app, ()) = boot_web_app(&[], LaunchValues::default(), prints_published, |app| {
            app.schedule.add_frame_end_system(|world| publish(world, "test.frame"));
            app.add_shutdown_hook("publishes", |world| {
                publish(world, "test.shutdown");
                Ok(())
            });
            Ok(())
        })
        .unwrap();

        app.update();
        assert_eq!(take_unprinted(&mut app), after_frame, "{prints_published}");
        app.shutdown().unwrap();
        assert_eq!(take_unprinted(&mut app), after_shutdown, "{prints_published}");
    }
}

#[test]
fn a_web_app_that_failed_to_boot_is_not_returned() {
    let shutdowns = Arc::new(AtomicUsize::new(0));
    let counted = shutdowns.clone();
    let error = boot_web_app::<()>(&[], LaunchValues::default(), true, |app| {
        app.add_shutdown_hook("web-boot-test", move |_| {
            counted.fetch_add(1, Ordering::SeqCst);
            Ok(())
        });
        Err(RuntimeError::Web("injected web boot failure".to_string()))
    })
    .err();
    assert!(matches!(error, Some(RuntimeError::Web(message)) if message == "injected web boot failure"));
    assert_eq!(shutdowns.load(Ordering::SeqCst), 1);
}

#[test]
fn successful_web_boot_transfers_app_ownership_without_shutdown() {
    let shutdowns = Arc::new(AtomicUsize::new(0));
    let drops = Arc::new(AtomicUsize::new(0));
    let app = app_with_shutdown_probe(shutdowns.clone(), drops.clone(), None);

    let (mut app, value) = run_owned_web_boot(app, |_| Ok(42_u32)).unwrap();

    assert_eq!(value, 42);
    assert_eq!(shutdowns.load(Ordering::SeqCst), 0);
    assert_eq!(drops.load(Ordering::SeqCst), 0);
    app.shutdown().expect("transferred App shutdown");
    drop(app);
    assert_eq!(shutdowns.load(Ordering::SeqCst), 1);
    assert_eq!(drops.load(Ordering::SeqCst), 1);
}

#[test]
fn failed_web_boot_shuts_down_and_drops_the_app() {
    let shutdowns = Arc::new(AtomicUsize::new(0));
    let drops = Arc::new(AtomicUsize::new(0));
    let app = app_with_shutdown_probe(shutdowns.clone(), drops.clone(), None);

    let error = match run_owned_web_boot::<()>(app, |_| Err(RuntimeError::Web("injected web boot failure".to_string())))
    {
        Ok(_) => panic!("web boot unexpectedly succeeded"),
        Err(error) => error,
    };

    assert!(matches!(
        error,
        RuntimeError::Web(message) if message == "injected web boot failure"
    ));
    assert_eq!(shutdowns.load(Ordering::SeqCst), 1);
    assert_eq!(drops.load(Ordering::SeqCst), 1);
}

#[test]
fn failed_web_boot_combines_boot_and_shutdown_failures() {
    let shutdowns = Arc::new(AtomicUsize::new(0));
    let drops = Arc::new(AtomicUsize::new(0));
    let app = app_with_shutdown_probe(shutdowns.clone(), drops.clone(), Some("injected web shutdown failure"));

    let error = match run_owned_web_boot::<()>(app, |_| Err(RuntimeError::Web("injected web boot failure".to_string())))
    {
        Ok(_) => panic!("web boot unexpectedly succeeded"),
        Err(error) => error,
    };

    match error {
        RuntimeError::WebBootAndShutdown { boot, shutdown } => {
            assert!(matches!(
                *boot,
                RuntimeError::Web(ref message) if message == "injected web boot failure"
            ));
            assert!(matches!(
                shutdown.failures(),
                [hook]
                    if hook.name() == "web-boot-test"
                        && hook.kind() == acacia_app::ShutdownHookFailureKind::Error
                        && hook.message() == "injected web shutdown failure"
            ));
        }
        other => panic!("expected combined web boot/shutdown failure, got {other}"),
    }
    assert_eq!(shutdowns.load(Ordering::SeqCst), 1);
    assert_eq!(drops.load(Ordering::SeqCst), 1);
}

#[cfg(not(feature = "scripting"))]
#[test]
fn scripting_off_web_boot_rejects_script_metadata() {
    assert!(reject_script_metadata_without_scripting(false).is_ok());
    assert!(matches!(
        reject_script_metadata_without_scripting(true),
        Err(RuntimeError::Web(message))
            if message == "web script metadata requires the `scripting` feature"
    ));
}

#[test]
fn only_ascii_whitespace_blanks_a_canvas_id() {
    assert!(canvas_id_is_blank(""));
    assert!(canvas_id_is_blank(" "));
    assert!(canvas_id_is_blank(" \t\r\n\x0c "));
    assert!(!canvas_id_is_blank("canvas"));
    assert!(!canvas_id_is_blank(" canvas "));
    assert!(!canvas_id_is_blank("\u{a0}"));
}
