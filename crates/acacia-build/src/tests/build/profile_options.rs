use super::*;
use acacia_asset::RuntimeRole;

#[test]
fn profile_paths_and_aot_reach_the_build_without_rewriting_the_project() {
    let root = tempfile::tempdir().unwrap();
    let manifest = "[project]\n[engine.packages]\nenabled = []\n[build]\nstartup_world = \"assets/old.acacia\"\n";
    std::fs::write(root.path().join("profile.acaprj"), manifest).unwrap();
    let mut ctx = BuildContext::new(
        root.path(),
        BuildProfile::Release,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    let options = BuildOptions {
        bundle_dir: Some("artifacts/player".into()),
        startup_node_asset: Some("assets/start.acacia".into()),
        aot: Some(true),
        ..Default::default()
    };
    assert_eq!(apply(&mut ctx, &options).unwrap(), Some(ManagedHostMode::NativeAot));
    let expected_bundle = dunce::canonicalize(root.path()).unwrap().join("artifacts/player");
    assert_eq!(ctx.paths.bundle_dir(), expected_bundle);
    assert_eq!(ctx.manifest.build.startup_world.as_deref(), Some("assets/start.acacia"));
    assert_eq!(
        std::fs::read_to_string(root.path().join("profile.acaprj")).unwrap(),
        manifest
    );
}

#[test]
fn a_profile_with_a_bad_startup_world_keeps_the_projects_world() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(
        root.path().join("profile.acaprj"),
        "[project]\n[engine.packages]\nenabled = []\n\
         [build]\nstartup_world = \"assets/old.acacia\"\n",
    )
    .unwrap();
    let mut ctx = BuildContext::new(
        root.path(),
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    let options = BuildOptions {
        startup_node_asset: Some("assets/start.toml".into()),
        ..Default::default()
    };
    assert_eq!(
        apply(&mut ctx, &options).unwrap_err().to_string(),
        "invalid startup_world: 'assets/start.toml' must name a .acacia file"
    );
    assert_eq!(ctx.manifest.build.startup_world.as_deref(), Some("assets/old.acacia"));
}

#[test]
fn fixed_runtimes_accept_matching_aot_choices_and_reject_conflicts() {
    for (target, profile, aot) in [
        (TargetPlatform::Linux, BuildProfile::Dev, false),
        (TargetPlatform::Android, BuildProfile::Release, true),
        (TargetPlatform::Web, BuildProfile::Release, false),
        (TargetPlatform::Bare, BuildProfile::Release, false),
    ] {
        let options = BuildOptions {
            aot: Some(aot),
            ..Default::default()
        };
        assert_eq!(managed_mode(target, profile, &options).unwrap(), None);
        let conflicting = BuildOptions {
            aot: Some(!aot),
            ..Default::default()
        };
        assert!(managed_mode(target, profile, &conflicting).is_err());
    }
    let options = BuildOptions {
        aot: Some(false),
        ..Default::default()
    };
    assert_eq!(
        managed_mode(TargetPlatform::Linux, BuildProfile::Release, &options).unwrap(),
        Some(ManagedHostMode::CoreClr)
    );
}

#[test]
fn required_aot_cannot_be_disabled_and_explains_why() {
    for target in [
        TargetPlatform::Android,
        TargetPlatform::Ios,
        TargetPlatform::IosSimulator,
    ] {
        let options = BuildOptions {
            aot: Some(false),
            ..Default::default()
        };
        let error = managed_mode(target, BuildProfile::Release, &options).unwrap_err();
        assert!(
            matches!(
                error,
                BuildError::Host(ref inner)
                    if matches!(
                        inner.as_ref(),
                        crate::error::HostBuildError::TargetRequiresAot { target: err_target }
                            if *err_target == target.package_token()
                    )
            ),
            "unexpected error: {error:?}"
        );
    }
}

#[test]
fn import_cache_retry_reaches_the_build_import() {
    use acacia_project::manifest::ImportCacheRetry;

    let root = tempfile::tempdir().unwrap();
    let manifest = "[project]\n[engine.packages]\nenabled = []\n";
    std::fs::write(root.path().join("profile.acaprj"), manifest).unwrap();
    let mut ctx = BuildContext::new(
        root.path(),
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    assert_eq!(ctx.import_cache_retry, None, "the project manifest decides");
    let options = BuildOptions {
        import_cache_retry: Some(ImportCacheRetry::Off),
        ..Default::default()
    };
    apply(&mut ctx, &options).unwrap();
    assert_eq!(ctx.import_cache_retry, Some(ImportCacheRetry::Off));
}

#[test]
fn a_bundle_folder_of_its_own_leaves_the_product_and_its_caches_where_every_build_has_them() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(
        root.path().join("shared.acaprj"),
        "[project]\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    let context = || {
        BuildContext::new(
            root.path(),
            BuildProfile::Dev,
            TargetPlatform::Linux,
            RuntimeRole::Server,
            None,
        )
        .unwrap()
    };
    let shared = context();
    let mut own = context();
    let folder = root.path().join("builds/runs/7-0/server-native");
    let options = BuildOptions {
        bundle_dir: Some(folder.clone()),
        ..Default::default()
    };
    apply(&mut own, &options).unwrap();

    assert_eq!(own.paths.bundle_dir(), folder);
    assert_ne!(shared.paths.bundle_dir(), folder);
    assert_eq!(own.paths.product_dir(), shared.paths.product_dir());
    assert_eq!(own.paths.cache_dir(), shared.paths.cache_dir());
    assert_eq!(own.paths.linked_dir(), shared.paths.linked_dir());
    assert_eq!(own.paths.data_dir(), shared.paths.data_dir());
}
