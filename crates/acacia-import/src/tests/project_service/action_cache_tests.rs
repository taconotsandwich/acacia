fn write_action_cache_manifest(project_root: &Path, action_cache: &str) {
    std::fs::write(
        project_root.join("acacia.toml"),
        format!(
            "[project]\nname = \"action-cache-test\"\n\n\
             [engine]\nversion = \"acacia-test-engine\"\n\n\
             [engine.packages]\nenabled = []\n\n\
             {action_cache}"
        ),
    )
    .expect("write action cache project manifest");
}

#[test]
fn project_action_cache_is_disabled_only_when_configuration_is_absent() {
    let project = tempfile::tempdir().expect("project tempdir");
    let project_root = project.path().canonicalize().expect("canonical project");
    write_action_cache_manifest(&project_root, "");

    let transport =
        super::action_cache::resolve_project_action_cache(&project_root, &ImportTarget::default())
            .expect("absent cache configuration");

    assert!(transport.is_none());
}

#[test]
fn project_action_cache_rejects_invalid_endpoint_and_token_environment() {
    let project = tempfile::tempdir().expect("project tempdir");
    let project_root = project.path().canonicalize().expect("canonical project");
    let target = ImportTarget::default();
    write_action_cache_manifest(
        &project_root,
        "[assets.action_cache]\nendpoint = \"file:///tmp/acacia-action-cache\"\n",
    );

    let invalid_endpoint =
        match super::action_cache::resolve_project_action_cache(&project_root, &target) {
        Ok(_) => panic!("non-HTTP endpoint must fail"),
        Err(failure) => failure,
    };
    assert_eq!(invalid_endpoint.phase(), ImportFailurePhase::Preparation);
    assert_eq!(invalid_endpoint.kind(), ImportFailureKind::InvalidInput);

    write_action_cache_manifest(
        &project_root,
        "[assets.action_cache]\n\
         endpoint = \"https://cache.example.invalid/acacia\"\n\
         bearer_token_env = \"not-a-canonical-name\"\n",
    );
    let invalid_environment =
        match super::action_cache::resolve_project_action_cache(&project_root, &target) {
            Ok(_) => panic!("noncanonical token environment must fail"),
            Err(failure) => failure,
        };
    assert_eq!(invalid_environment.phase(), ImportFailurePhase::Preparation);
    assert_eq!(invalid_environment.kind(), ImportFailureKind::InvalidInput);
}

#[test]
fn project_action_cache_requires_the_named_bearer_token() {
    let project = tempfile::tempdir().expect("project tempdir");
    let project_root = project.path().canonicalize().expect("canonical project");
    let environment = format!(
        "ACACIA_ACTION_CACHE_TOKEN_{}",
        AssetId::new()
            .to_string()
            .replace('-', "_")
            .to_ascii_uppercase()
    );
    // FIXME: Audit that the environment access only happens in single-threaded code.
    unsafe { std::env::remove_var(&environment) };
    write_action_cache_manifest(
        &project_root,
        &format!(
            "[assets.action_cache]\n\
             endpoint = \"https://cache.example.invalid/acacia\"\n\
             bearer_token_env = \"{environment}\"\n"
        ),
    );

    let failure =
        match super::action_cache::resolve_project_action_cache(
            &project_root,
            &ImportTarget::default(),
        ) {
            Ok(_) => panic!("missing named token must fail"),
            Err(failure) => failure,
        };

    assert_eq!(failure.phase(), ImportFailurePhase::Preparation);
    assert_eq!(failure.kind(), ImportFailureKind::InvalidInput);
    assert!(failure.to_string().contains(&environment));
}
