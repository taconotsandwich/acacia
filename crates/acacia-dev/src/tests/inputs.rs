fn probe_step(program: &'static str, args: Vec<&'static str>) -> Step {
    test_step("probe", program, args)
}

fn all_tier_steps() -> Vec<Step> {
    let mut steps = Vec::new();
    for tier in VerifyTier::ALL {
        for step in tier.steps() {
            if !steps.iter().any(|seen: &Step| seen.name == step.name) {
                steps.push(step);
            }
        }
    }
    steps
}

fn tier_step(name: &str) -> Step {
    all_tier_steps()
        .into_iter()
        .find(|step| step.name == name)
        .unwrap_or_else(|| panic!("no verify step named {name:?}"))
}

#[test]
fn cargo_package_flags_are_collected_in_both_spellings() {
    assert_eq!(
        cargo_scoped_packages(&probe_step("cargo", vec!["test", "-p", "acacia-node"])),
        Some(vec!["acacia-node".to_string()])
    );
    assert_eq!(
        cargo_scoped_packages(&probe_step(
            "cargo",
            vec!["build", "--package", "acacia-node"]
        )),
        Some(vec!["acacia-node".to_string()])
    );
    assert_eq!(
        cargo_scoped_packages(&probe_step(
            "cargo",
            vec!["check", "--package=acacia-node"]
        )),
        Some(vec!["acacia-node".to_string()])
    );
    assert_eq!(
        cargo_scoped_packages(&probe_step(
            "cargo",
            vec!["test", "--locked", "-p", "acacia-node", "-p", "acacia-ui"]
        )),
        Some(vec!["acacia-node".to_string(), "acacia-ui".to_string()])
    );
}

#[test]
fn commands_without_a_scoped_package_graph_take_the_whole_tree() {
    // No package to scope to.
    assert_eq!(
        cargo_scoped_packages(&probe_step("cargo", vec!["test", "--workspace"])),
        None
    );
    // `-p` names the harness that runs the task, not the surface it inspects.
    assert_eq!(
        cargo_scoped_packages(&probe_step(
            "cargo",
            vec!["run", "-p", "acacia-dev", "--", "line-cap"]
        )),
        None
    );
    // Not a cargo build at all.
    assert_eq!(
        cargo_scoped_packages(&probe_step(
            "dotnet",
            vec!["test", "-p", "dotnet/Acacia/Engine/Tests/Acacia.Engine.Tests.csproj"]
        )),
        None
    );
    // A package flag spelled in a form this parser does not read.
    assert_eq!(
        cargo_scoped_packages(&probe_step("cargo", vec!["test", "-pacacia-node"])),
        None
    );
    // Past the separator the words belong to the test harness.
    assert_eq!(
        cargo_scoped_packages(&probe_step("cargo", vec!["test", "--", "-p", "x"])),
        None
    );
}

#[test]
fn dotnet_steps_scope_to_managed_sources_and_binding_inputs() {
    let root = workspace_root().expect("workspace root");
    let steps = [
        probe_step(
            "dotnet",
            vec![
                "test",
                "dotnet/Acacia/Engine/Tests/Acacia.Engine.Tests.csproj",
            ],
        ),
        probe_step("python3", vec!["scripts/check.py"]),
    ];

    let pathspecs = step_pathspecs(&root, &steps);
    assert_eq!(
        pathspecs[0],
        vec![
            ".config/dotnet-tools.json".to_string(),
            "bindings".to_string(),
            "dotnet".to_string(),
        ],
        "dotnet steps must bind the managed tree, generated native bindings, and pinned tools"
    );
    assert_eq!(
        pathspecs[1],
        vec![".".to_string()],
        "unknown non-cargo programs must remain conservatively whole-tree"
    );
}

#[test]
fn workspace_steps_resolve_to_their_own_dependency_closures() {
    let root = workspace_root().expect("workspace root");
    // Resolved in one batch so the whole test costs a single `cargo metadata`.
    let steps = vec![
        tier_step("physics 2D API tests"),
        tier_step("editor shell unit tests"),
        tier_step("deterministic acceptance scenarios"),
        tier_step("source line cap check"),
        tier_step("clippy warnings ratchet"),
        tier_step("C# Engine tests"),
        tier_step("editor baseline clippy"),
        tier_step("rustfmt check"),
        tier_step("dev runner unit tests"),
    ];
    let pathspecs = step_pathspecs(&root, &steps);

    let physics = &pathspecs[0];
    assert!(physics.contains(&"crates/acacia-physics2d".to_string()), "{physics:?}");
    assert!(physics.contains(&"Cargo.lock".to_string()), "{physics:?}");
    assert!(physics.contains(&"Cargo.toml".to_string()), "{physics:?}");
    assert!(
        !physics.contains(&"crates/acacia-gltf".to_string()),
        "a crate outside the closure must stay out: {physics:?}"
    );
    assert!(
        !physics.contains(&".".to_string()),
        "a resolved closure must not widen to the whole tree: {physics:?}"
    );

    let shell = &pathspecs[1];
    assert!(shell.contains(&"crates/acacia-editor-shell".to_string()), "{shell:?}");
    // A transitive dependency the shell alone reaches.
    assert!(shell.contains(&"crates/acacia-gizmos".to_string()), "{shell:?}");

    // Scenario data the acceptance features load by name.
    assert!(
        pathspecs[2].contains(&"samples/core".to_string()),
        "{:?}",
        pathspecs[2]
    );

    assert_eq!(
        pathspecs[5],
        vec![
            ".config/dotnet-tools.json".to_string(),
            "bindings".to_string(),
            "dotnet".to_string(),
        ],
        "managed tests must not widen to the whole repository"
    );

    for index in [3, 4, 6, 7, 8] {
        assert_eq!(
            pathspecs[index],
            vec![".".to_string()],
            "{} must fingerprint the whole tree",
            steps[index].name
        );
    }
}

#[test]
fn verify_step_extra_inputs_name_real_steps() {
    let names: Vec<&str> = all_tier_steps().iter().map(|step| step.name).collect();
    for (name, _) in STEP_EXTRA_INPUTS {
        assert!(
            names.contains(name),
            "extra inputs are keyed on {name:?}, which no tier defines"
        );
    }
}

fn write_member(root: &Path, name: &str, manifest: &str) {
    let dir = root.join("crates").join(name);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("Cargo.toml"), manifest).unwrap();
    std::fs::write(dir.join("src/lib.rs"), b"pub fn value() -> u8 { 1 }\n").unwrap();
}

/// A scratch workspace where `alpha` depends on `beta`, dev-depends on `delta`,
/// `beta` dev-depends on `epsilon`, and `gamma` stands apart.
fn init_scratch_workspace() -> tempfile::TempDir {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    std::fs::write(
        root.join("Cargo.toml"),
        b"[workspace]\nresolver = \"2\"\nmembers = [\"crates/*\"]\n",
    )
    .unwrap();
    write_member(
        root,
        "alpha",
        "[package]\nname = \"alpha\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\nbeta = { path = \"../beta\" }\n\n[dev-dependencies]\ndelta = { path = \"../delta\" }\n",
    );
    write_member(
        root,
        "beta",
        "[package]\nname = \"beta\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dev-dependencies]\nepsilon = { path = \"../epsilon\" }\n",
    );
    for name in ["gamma", "delta", "epsilon"] {
        write_member(
            root,
            name,
            &format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"),
        );
    }
    run_git(root, &["init"]);
    run_git(root, &["config", "user.email", "test@example.com"]);
    run_git(root, &["config", "user.name", "Inputs Test"]);
    run_git(root, &["config", "commit.gpgsign", "false"]);
    run_git(root, &["add", "."]);
    run_git(root, &["commit", "-m", "workspace"]);
    temp
}

#[test]
fn closure_takes_top_level_dev_dependencies_but_not_deeper_ones() {
    let temp = init_scratch_workspace();
    let step = probe_step("cargo", vec!["test", "-p", "alpha"]);
    let pathspecs = step_pathspecs(temp.path(), std::slice::from_ref(&step));

    let resolved = &pathspecs[0];
    assert!(resolved.contains(&"crates/alpha".to_string()), "{resolved:?}");
    assert!(resolved.contains(&"crates/beta".to_string()), "{resolved:?}");
    assert!(
        resolved.contains(&"crates/delta".to_string()),
        "cargo test builds the root package's dev-dependencies: {resolved:?}"
    );
    assert!(
        !resolved.contains(&"crates/epsilon".to_string()),
        "a dependency's own dev-dependencies are never compiled: {resolved:?}"
    );
    assert!(
        !resolved.contains(&"crates/gamma".to_string()),
        "an unrelated member must stay out: {resolved:?}"
    );
}

#[test]
fn scoped_step_fingerprints_ignore_edits_outside_their_closure() {
    let temp = init_scratch_workspace();
    let root = temp.path();
    let step = probe_step("cargo", vec!["test", "-p", "alpha"]);
    // Resolved first: `cargo metadata` may write the lockfile the scope covers.
    let pathspecs = step_pathspecs(root, std::slice::from_ref(&step));

    let fingerprint = |pathspecs: &[String]| {
        FingerprintMemo::default()
            .fingerprint(root, pathspecs, "salt")
            .expect("fingerprint the scratch workspace")
    };
    let first = fingerprint(&pathspecs[0]);

    std::fs::write(root.join("crates/gamma/src/lib.rs"), b"pub fn value() -> u8 { 2 }\n").unwrap();
    assert_eq!(
        first,
        fingerprint(&pathspecs[0]),
        "an edit outside the closure must keep the step cached"
    );

    std::fs::write(root.join("crates/beta/src/lib.rs"), b"pub fn value() -> u8 { 2 }\n").unwrap();
    assert_ne!(
        first,
        fingerprint(&pathspecs[0]),
        "an edit inside the closure must invalidate the step"
    );
}

#[test]
fn dotnet_fingerprint_ignores_unrelated_rust_but_tracks_managed_and_binding_edits() {
    let temp = init_scratch_workspace();
    let root = temp.path();
    for directory in ["dotnet/Acacia/Engine", "bindings/output", ".config"] {
        std::fs::create_dir_all(root.join(directory)).unwrap();
    }
    std::fs::write(
        root.join("dotnet/Acacia/Engine/Engine.cs"),
        b"public static class Engine { }\n",
    )
    .unwrap();
    std::fs::write(
        root.join("bindings/output/ffi_types.rs"),
        b"pub const ABI: u32 = 1;\n",
    )
    .unwrap();
    std::fs::write(root.join(".config/dotnet-tools.json"), b"{\"version\":1}\n").unwrap();
    run_git(root, &["add", "."]);
    run_git(root, &["commit", "-m", "managed inputs"]);

    let step = probe_step(
        "dotnet",
        vec![
            "test",
            "dotnet/Acacia/Engine/Tests/Acacia.Engine.Tests.csproj",
        ],
    );
    let pathspecs = step_pathspecs(root, std::slice::from_ref(&step));
    let fingerprint = || {
        FingerprintMemo::default()
            .fingerprint(root, &pathspecs[0], "salt")
            .expect("fingerprint the scratch workspace")
    };
    let baseline = fingerprint();

    std::fs::write(
        root.join("crates/gamma/src/lib.rs"),
        b"pub fn value() -> u8 { 2 }\n",
    )
    .unwrap();
    assert_eq!(
        baseline,
        fingerprint(),
        "an unrelated Rust edit must keep the dotnet fingerprint stable"
    );

    std::fs::write(
        root.join("dotnet/Acacia/Engine/Engine.cs"),
        b"public static class Engine { public const int Abi = 2; }\n",
    )
    .unwrap();
    let managed_edit = fingerprint();
    assert_ne!(
        baseline, managed_edit,
        "a managed source edit must invalidate the dotnet fingerprint"
    );

    std::fs::write(
        root.join("bindings/output/ffi_types.rs"),
        b"pub const ABI: u32 = 2;\n",
    )
    .unwrap();
    let binding_edit = fingerprint();
    assert_ne!(
        managed_edit, binding_edit,
        "a native binding edit must invalidate the dotnet fingerprint"
    );

    std::fs::write(root.join(".config/dotnet-tools.json"), b"{\"version\":2}\n").unwrap();
    assert_ne!(
        binding_edit,
        fingerprint(),
        "a pinned dotnet tool change must invalidate the dotnet fingerprint"
    );
}
