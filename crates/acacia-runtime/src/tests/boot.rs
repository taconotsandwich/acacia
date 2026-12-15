use super::*;

#[test]
fn explicit_missing_and_relative_data_paths_fail_before_preparation() {
    let directory = tempfile::tempdir().unwrap();
    for path in [PathBuf::from("relative/data"), directory.path().join("missing")] {
        let mut prepared = false;
        let result = build_app(AppBoot::at(&path).prepare(|_, _| {
            prepared = true;
            Ok(())
        }));
        let error = result.err().expect("invalid data must fail startup");
        assert!(
            error
                .to_string()
                .contains("application data directory must be absolute")
                || error.to_string().contains("runtime data directory is incomplete")
        );
        assert!(!prepared);
    }
}

/// Engine packages the boot needs before scripts are wired. Every native
/// script fixture linked into this binary is wired, and the physics one
/// declares access to `Rigidbody3D`, which only the physics package registers.
#[cfg(not(feature = "native-plugin-embedded"))]
const FIXTURE_PACKAGES: &[&str] = if cfg!(all(feature = "scripting-rs", feature = "acacia-physics3d")) {
    &["acacia-physics3d"]
} else {
    &[]
};

#[cfg(not(feature = "native-plugin-embedded"))]
fn fixture() -> tempfile::TempDir {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(
        directory.path().join("runtime.bin"),
        crate::project_boot::encode_runtime_manifest_with_packages(FIXTURE_PACKAGES),
    )
    .unwrap();
    std::fs::write(
        directory.path().join("catalog.bin"),
        acacia_loader::BinaryCatalog::encode(&[], &[]).unwrap(),
    )
    .unwrap();
    directory
}

#[cfg(not(feature = "native-plugin-embedded"))]
#[test]
fn production_boot_prepares_and_shuts_down_application_services() {
    let directory = fixture();
    let prepared = std::rc::Rc::new(std::cell::Cell::new(false));
    let preparation = std::rc::Rc::clone(&prepared);
    let shutdowns = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let cleanup = std::sync::Arc::clone(&shutdowns);
    let mut app = build_app(AppBoot::at(directory.path()).prepare(|app, info| {
        assert_eq!(info.data_dir, directory.path());
        assert!(app.world.get_resource::<acacia_loader::AssetServer>().is_some());
        preparation.set(true);
        app.add_shutdown_hook("application-service", move |_| {
            cleanup.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(())
        });
        Ok(())
    }))
    .unwrap();
    assert!(prepared.get());
    assert_eq!(shutdowns.load(std::sync::atomic::Ordering::SeqCst), 0);
    app.shutdown().unwrap();
    assert_eq!(shutdowns.load(std::sync::atomic::Ordering::SeqCst), 1);
}

#[cfg(not(feature = "native-plugin-embedded"))]
#[test]
fn failed_preparation_cleans_up_registered_services() {
    #[derive(Debug, PartialEq, Eq)]
    struct SetupFailed;
    impl std::fmt::Display for SetupFailed {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("service setup failed")
        }
    }
    impl std::error::Error for SetupFailed {}

    #[derive(Debug, PartialEq, Eq)]
    struct CleanupFailed;
    impl std::fmt::Display for CleanupFailed {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("cleanup failed")
        }
    }
    impl std::error::Error for CleanupFailed {}

    let directory = fixture();
    let shutdowns = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let cleanup = std::sync::Arc::clone(&shutdowns);
    let result = build_app(AppBoot::at(directory.path()).prepare(|app, _| {
        app.add_shutdown_hook("application-service", move |_| {
            cleanup.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Err(Box::new(CleanupFailed))
        });
        Err(Box::new(SetupFailed))
    }));
    let error = result.err().expect("preparation must fail startup");
    assert_eq!(
        std::error::Error::source(&error)
            .and_then(std::error::Error::source)
            .and_then(|source| source.downcast_ref::<SetupFailed>()),
        Some(&SetupFailed)
    );
    match error {
        AppPreparationError::StartupAndShutdown { startup, shutdown } => {
            assert_eq!(
                std::error::Error::source(&startup).and_then(|source| source.downcast_ref::<SetupFailed>()),
                Some(&SetupFailed)
            );
            assert!(matches!(
                shutdown.failures(),
                [hook]
                    if hook.name() == "application-service"
                        && hook.kind() == acacia_app::ShutdownHookFailureKind::Error
                        && std::error::Error::source(hook)
                            .and_then(|source| source.downcast_ref::<CleanupFailed>())
                            == Some(&CleanupFailed)
            ));
        }
        other => panic!("expected combined startup/shutdown failure, got {other}"),
    }
    assert_eq!(shutdowns.load(std::sync::atomic::Ordering::SeqCst), 1);
}

#[cfg(not(feature = "native-plugin-embedded"))]
#[test]
fn app_boot_overrides_apply_data_dir() {
    let directory = fixture();
    let app = build_app(AppBoot::default().overrides(EnvOverrides {
        data_dir: Some(directory.path().to_path_buf()),
        ..EnvOverrides::default()
    }))
    .unwrap();
    assert!(app.world.get_resource::<acacia_loader::AssetServer>().is_some());
}
