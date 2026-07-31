#[test]
fn cache_tool_identity_probes_the_invoked_tool_family() {
    let probe = |program: &std::ffi::OsStr, args: &[&str]| {
        format!("{} {args:?}", program.to_string_lossy())
    };
    let cargo = tool_identity_with(
        "cargo",
        Some(std::ffi::OsStr::new("/toolchain/rustc")),
        probe,
    );
    let dotnet = tool_identity_with("dotnet", None, probe);

    assert!(cargo.contains("invoked-program=\"cargo\""), "{cargo}");
    assert!(cargo.contains("cargo [\"-Vv\"]"), "{cargo}");
    assert!(cargo.contains("/toolchain/rustc [\"-vV\"]"), "{cargo}");
    assert!(dotnet.contains("invoked-program=\"dotnet\""), "{dotnet}");
    assert!(dotnet.contains("dotnet [\"--info\"]"), "{dotnet}");
    assert!(!dotnet.contains("rustc="), "{dotnet}");

    let dotnet_8 = tool_identity_with("dotnet", None, |_, _| "8.0".to_string());
    let dotnet_9 = tool_identity_with("dotnet", None, |_, _| "9.0".to_string());
    assert_ne!(
        dotnet_8, dotnet_9,
        "a tool version change must invalidate cache identity"
    );
}

#[test]
fn cache_identity_tracks_all_inherited_environment_unless_overridden() {
    let variables = |pairs: &[(&str, &str)]| {
        pairs
            .iter()
            .map(|(key, value)| {
                (
                    std::ffi::OsString::from(key),
                    std::ffi::OsString::from(value),
                )
            })
            .collect::<Vec<_>>()
    };

    let rust_debug = inherited_environment_identity_from(
        "cargo",
        &[],
        variables(&[("RUSTFLAGS", "-Cdebug-assertions=yes")]),
    );
    let rust_release = inherited_environment_identity_from(
        "cargo",
        &[],
        variables(&[("RUSTFLAGS", "-Cdebug-assertions=no")]),
    );
    assert_ne!(rust_debug, rust_release);

    let dotnet_8 = inherited_environment_identity_from(
        "dotnet",
        &[],
        variables(&[("DOTNET_ROLL_FORWARD", "Major")]),
    );
    let dotnet_9 = inherited_environment_identity_from(
        "dotnet",
        &[],
        variables(&[("DOTNET_ROLL_FORWARD", "LatestMajor")]),
    );
    assert_ne!(dotnet_8, dotnet_9);

    for name in ["Path", "MSBuildSDKsPath"] {
        let first =
            inherited_environment_identity_from("dotnet", &[], variables(&[(name, "first")]));
        let second =
            inherited_environment_identity_from("dotnet", &[], variables(&[(name, "second")]));
        assert_ne!(
            first, second,
            "Windows-style environment key {name} must affect managed cache identity"
        );
    }

    for name in ["PKG_CONFIG_PATH", "CMAKE_PREFIX_PATH"] {
        let first =
            inherited_environment_identity_from("cargo", &[], variables(&[(name, "first")]));
        let second =
            inherited_environment_identity_from("cargo", &[], variables(&[(name, "second")]));
        assert_ne!(
            first, second,
            "native build environment key {name} must affect Cargo cache identity"
        );
    }

    let unrelated_a =
        inherited_environment_identity_from("cargo", &[], variables(&[("UNRELATED", "a")]));
    let unrelated_b =
        inherited_environment_identity_from("cargo", &[], variables(&[("UNRELATED", "b")]));
    assert_ne!(
        unrelated_a, unrelated_b,
        "unclassified build-script inputs must not be silently omitted"
    );

    let fixed_feature_path_a = inherited_environment_identity_from(
        "cargo",
        &["ACACIA_ACCEPTANCE_FEATURES"],
        variables(&[("ACACIA_ACCEPTANCE_FEATURES", "/tmp/a")]),
    );
    let fixed_feature_path_b = inherited_environment_identity_from(
        "cargo",
        &["ACACIA_ACCEPTANCE_FEATURES"],
        variables(&[("ACACIA_ACCEPTANCE_FEATURES", "/tmp/b")]),
    );
    assert_eq!(
        fixed_feature_path_a, fixed_feature_path_b,
        "a verifier-owned environment binding replaces the ambient value"
    );

    let overridden_path_a =
        inherited_environment_identity_from("dotnet", &["PATH"], variables(&[("Path", "a")]));
    let overridden_path_b =
        inherited_environment_identity_from("dotnet", &["PATH"], variables(&[("Path", "b")]));
    if cfg!(windows) {
        assert_eq!(
            overridden_path_a, overridden_path_b,
            "Windows environment overrides must match keys case-insensitively"
        );
    } else {
        assert_ne!(
            overridden_path_a, overridden_path_b,
            "Unix environment overrides must preserve case-sensitive key identity"
        );
    }

    let step = test_step("timeout identity", "true", vec![]);
    assert_ne!(
        step.fingerprint_salt(Duration::from_secs(60)),
        step.fingerprint_salt(Duration::from_secs(120)),
        "effective timeout changes must invalidate a cached pass"
    );
}

#[test]
fn cache_identity_hashes_effective_environment_file_contents() {
    let repo = init_scratch_repo();
    let external = tempfile::tempdir().unwrap();
    let inherited_path = external.path().join("inherited.acsl");
    let explicit_path = external.path().join("explicit.acsl");
    std::fs::write(&inherited_path, b"inherited-one").unwrap();
    std::fs::write(&explicit_path, b"explicit-one").unwrap();
    let variables = |path: &Path| {
        vec![(
            std::ffi::OsString::from("ACACIA_SHADER_LIBRARY_PATH"),
            path.as_os_str().to_owned(),
        )]
    };

    let first =
        environment_file_identity_from(repo.path(), "cargo", &[], &[], variables(&inherited_path))
            .unwrap();
    std::fs::write(&inherited_path, b"inherited-two").unwrap();
    let second =
        environment_file_identity_from(repo.path(), "cargo", &[], &[], variables(&inherited_path))
            .unwrap();
    assert_ne!(
        first, second,
        "changing a file-valued build input at the same path must invalidate the cache"
    );

    let explicit_path_text = explicit_path.to_str().unwrap();
    let explicit = environment_file_identity_from(
        repo.path(),
        "cargo",
        &[("ACACIA_SHADER_LIBRARY_PATH", explicit_path_text)],
        &[],
        variables(&inherited_path),
    )
    .unwrap();
    std::fs::write(&inherited_path, b"inherited-three").unwrap();
    assert_eq!(
        environment_file_identity_from(
            repo.path(),
            "cargo",
            &[("ACACIA_SHADER_LIBRARY_PATH", explicit_path_text)],
            &[],
            variables(&inherited_path),
        )
        .unwrap(),
        explicit,
        "the verifier-owned effective value must replace the inherited file input"
    );
    std::fs::write(&explicit_path, b"explicit-two").unwrap();
    assert_ne!(
        environment_file_identity_from(
            repo.path(),
            "cargo",
            &[("ACACIA_SHADER_LIBRARY_PATH", explicit_path_text)],
            &[],
            variables(&inherited_path),
        )
        .unwrap(),
        explicit,
        "changing the effective explicit file input must invalidate the cache"
    );
    std::fs::remove_file(&explicit_path).unwrap();
    assert!(
        environment_file_identity_from(
            repo.path(),
            "cargo",
            &[("ACACIA_SHADER_LIBRARY_PATH", explicit_path_text)],
            &[],
            variables(&inherited_path),
        )
        .is_none(),
        "an unreadable effective file input must disable cache reuse"
    );
}

#[test]
fn step_cache_fingerprint_reads_the_current_tree_at_each_reuse_decision() {
    let repo = init_scratch_repo();
    let step = test_step("current tree", "true", vec![]);
    let first = step_fingerprint(repo.path(), &step, true, step.timeout).unwrap();

    std::fs::write(repo.path().join("tracked.txt"), b"changed\n").unwrap();
    let second = step_fingerprint(repo.path(), &step, true, step.timeout).unwrap();

    assert_ne!(
        first, second,
        "a prior step's workspace mutation must invalidate a later reuse decision"
    );
}

#[test]
fn test_bearing_commands_never_reuse_cached_passes() {
    for step in [
        test_step("Rust tests", "cargo", vec!["test", "-p", "fixture"]),
        test_step(
            "toolchain-prefixed Rust tests",
            "cargo",
            vec!["+stable", "test", "-p", "fixture"],
        ),
        test_step("managed tests", "dotnet", vec!["test", "Tests.csproj"]),
    ] {
        assert!(
            !step.cache_eligible(),
            "{} must execute instead of reusing stale external inputs",
            step.name
        );
    }
    assert!(test_step("compile check", "cargo", vec!["check", "-p", "fixture"]).cache_eligible());
    assert!(
        !test_step(
            "acceptance runner",
            "cargo",
            vec!["test", "-p", "acacia-acceptance", "--test", "acceptance"],
        )
        .with_evidence(EvidencePolicy::acceptance_artifact(
            "acceptance.ndjson",
            AcceptancePartition::Headless,
        ))
        .cache_eligible(),
        "canonical acceptance evidence must never reuse a prior output qualification"
    );
}
