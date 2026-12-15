use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use acacia_ecs::Resource;

use super::*;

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
            Some(error) => Err(error.to_string()),
            None => Ok(()),
        }
    });
    app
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
fn a_canvas_id_of_only_a_non_ascii_space_is_not_empty() {
    // Only ASCII whitespace blanks an id; a no-break space is looked up
    // verbatim and fails later, against the DOM.
    let error = match canvas_by_id("\u{a0}") {
        Ok(_) => panic!("a no-break space must not resolve to a canvas"),
        Err(error) => error,
    };
    assert!(!error.to_string().contains("canvas id is empty"));

    assert!(matches!(
        canvas_by_id(" "),
        Err(RuntimeError::Web(message)) if message == "canvas id is empty"
    ));
}
