use super::*;
use crate::test_support::catalog_step;

fn fixture_members() -> Vec<(PathBuf, String)> {
    [
        ("crates/acacia-core", "acacia-core"),
        ("crates/acacia-ui", "acacia-ui"),
        ("crates/acacia-ui/fixtures/probe", "acacia-ui-probe"),
        ("crates/acacia-editor", "acacia-editor"),
        ("crates/acacia-shell", "acacia-shell"),
        ("crates/acacia-tool", "acacia-tool"),
    ]
    .into_iter()
    .map(|(folder, name)| (PathBuf::from(folder), name.to_owned()))
    .collect()
}

/// acacia-ui's code uses acacia-core, acacia-editor's uses acacia-ui and
/// acacia-shell's uses acacia-editor; only acacia-tool's tests use acacia-ui.
fn fixture_dependents() -> BTreeMap<String, BTreeMap<String, Use>> {
    let mut dependents = BTreeMap::<String, BTreeMap<String, Use>>::new();
    for (name, dependent, using) in [
        ("acacia-core", "acacia-ui", Use::Code),
        ("acacia-ui", "acacia-editor", Use::Code),
        ("acacia-ui", "acacia-tool", Use::Tests),
        ("acacia-editor", "acacia-shell", Use::Code),
    ] {
        dependents
            .entry(name.to_owned())
            .or_default()
            .insert(dependent.to_owned(), using);
    }
    dependents
}

fn steps() -> Vec<CatalogStep> {
    vec![
        catalog_step(
            "breadth.acacia-core",
            Some("libtest"),
            &["cargo", "test", "-p", "acacia-core"],
        ),
        catalog_step(
            "breadth.acacia-ui",
            Some("libtest"),
            &["cargo", "test", "-p", "acacia-ui"],
        ),
        catalog_step(
            "feature-coverage.acacia-ui.x86_64-unknown-linux-gnu.each",
            None,
            &[
                "cargo",
                "hack",
                "check",
                "--no-dev-deps",
                "-p",
                "acacia-ui",
                "--each-feature",
            ],
        ),
        catalog_step(
            "breadth.acacia-editor",
            Some("libtest"),
            &["cargo", "test", "-p", "acacia-editor"],
        ),
        catalog_step(
            "breadth.acacia-shell",
            Some("libtest"),
            &["cargo", "test", "-p", "acacia-shell"],
        ),
        catalog_step(
            "breadth.acacia-tool",
            Some("libtest"),
            &["cargo", "test", "-p", "acacia-tool"],
        ),
        catalog_step(
            "fast.tool-run",
            None,
            &["cargo", "run", "-p", "acacia-tool", "--", "check"],
        ),
        catalog_step("fast.workspace-check", None, &["cargo", "check", "--workspace"]),
        catalog_step(
            "coreclr.engine-build",
            None,
            &["dotnet", "build", "dotnet/Engine/Acacia.Engine.csproj"],
        ),
        catalog_step(
            "fast.engine-tests",
            Some("dotnet"),
            &["dotnet", "test", "dotnet/Engine/Tests/Acacia.Engine.Tests.csproj"],
        ),
    ]
}

fn project(name: &str, folder: &str, links: &[&str], references: &[&str], library: bool) -> managed::Project {
    managed::Project {
        name: name.to_owned(),
        folder: PathBuf::from(folder),
        links: links.iter().map(|link| (*link).to_owned()).collect(),
        references: references.iter().map(|reference| (*reference).to_owned()).collect(),
        library,
    }
}

/// The engine library, its tests, which link acacia-ui's fixtures, and a
/// benchmark executable no step builds.
fn fixture_projects() -> Vec<managed::Project> {
    vec![
        project("Acacia.Engine", "dotnet/Engine", &[], &[], true),
        project(
            "Acacia.Engine.Tests",
            "dotnet/Engine/Tests",
            &["crates/acacia-ui/tests/fixtures/*.json"],
            &["Acacia.Engine"],
            false,
        ),
        project("Acacia.Bench", "dotnet/Bench", &[], &["Acacia.Engine"], false),
    ]
}

fn covered(paths: &[&str]) -> Covering {
    let paths = paths.iter().map(|path| (*path).to_owned()).collect::<Vec<_>>();
    covering(
        &steps(),
        &fixture_members(),
        &fixture_dependents(),
        &fixture_projects(),
        &paths,
    )
    .unwrap()
}

fn ids(ids: &[&str]) -> Vec<String> {
    ids.iter().map(|id| (*id).to_owned()).collect()
}

fn members_of(packages: &[&str], tests: bool) -> Reach {
    Reach::Members {
        packages: packages.iter().map(|name| (*name).to_owned()).collect(),
        tests,
    }
}

#[test]
fn a_path_belongs_to_the_innermost_member_folder_that_holds_it() {
    let members = fixture_members();
    assert_eq!(
        owner(&members, Path::new("crates/acacia-ui/src/lib.rs")),
        Some("acacia-ui")
    );
    assert_eq!(
        owner(&members, Path::new("crates/acacia-ui/fixtures/probe/src/main.rs")),
        Some("acacia-ui-probe")
    );
    // Folders match by whole components, not by text.
    assert_eq!(owner(&members, Path::new("crates/acacia-ui-text/src/lib.rs")), None);
    assert_eq!(owner(&members, Path::new("Cargo.toml")), None);
}

#[test]
fn a_step_reaches_the_packages_its_cargo_command_selects() {
    let reach_of = |id: &str, command: &[&str]| reach(&catalog_step(id, None, command));
    assert_eq!(
        reach_of(
            "named.two",
            &["cargo", "test", "-p", "acacia-ui", "--package", "acacia-core"]
        )
        .unwrap(),
        members_of(&["acacia-core", "acacia-ui"], true)
    );
    assert_eq!(
        reach_of("named.run", &["cargo", "run", "-p", "acacia-tool", "--", "--tests"]).unwrap(),
        members_of(&["acacia-tool"], false)
    );
    assert_eq!(
        reach_of("named.build-tests", &["cargo", "build", "-p", "acacia-tool", "--tests"]).unwrap(),
        members_of(&["acacia-tool"], true)
    );
    assert_eq!(
        reach_of("named.all", &["cargo", "test", "--workspace"]).unwrap(),
        Reach::Workspace
    );
    assert_eq!(reach_of("named.bare", &["cargo", "clippy"]).unwrap(), Reach::Workspace);
    assert_eq!(
        reach_of(
            "feature-coverage.acacia-ui.wasm32-unknown-unknown.each",
            &["cargo", "hack", "check"]
        )
        .unwrap(),
        members_of(&["acacia-ui"], false)
    );
    assert_eq!(
        reach_of("coreclr.engine-build", &["dotnet", "build"]).unwrap(),
        members_of(&[], false)
    );
    let error = reach_of("named.manifest", &["cargo", "test", "--manifest-path", "x/Cargo.toml"]).unwrap_err();
    assert!(
        matches!(error, CoveringError::StepManifestPathWithoutPackage { ref step_id } if step_id == "named.manifest"),
        "{error}"
    );
}

#[test]
fn a_just_prove_step_reaches_the_code_of_the_runner_prove_builds() {
    let reach_of = |command: &[&str]| reach(&catalog_step("named.just", None, command)).unwrap();
    assert_eq!(
        reach_of(&["just", "prove", "mutants", "render"]),
        members_of(&["acacia-dev-check"], false)
    );
    // Other recipes and other programs naming `prove` reach no member.
    assert_eq!(reach_of(&["just", "lint", "fmt"]), members_of(&[], false));
    assert_eq!(reach_of(&["dotnet", "prove"]), members_of(&[], false));
}

#[test]
fn a_change_to_the_prove_runner_selects_the_mutation_score_step() {
    let root = acacia_dev_support::workspace_root().unwrap();
    let metadata = acacia_dev_support::workspace_metadata(&root).unwrap();
    let covering = covering(
        &catalog_steps(&root).unwrap(),
        &members(&root, &metadata).unwrap(),
        &dependents(&metadata),
        &[],
        &["crates/acacia-dev-check/src/mutants/ledger.rs".to_owned()],
    )
    .unwrap();
    assert!(
        covering.steps.contains(&"quality.mutation-score".to_owned()),
        "{:?}",
        covering.steps
    );
}

#[test]
fn a_change_selects_its_members_steps_and_their_direct_dependents_steps() {
    assert_eq!(
        covered(&["crates/acacia-ui/src/lib.rs"]),
        Covering {
            steps: [
                "breadth.acacia-ui",
                "feature-coverage.acacia-ui.x86_64-unknown-linux-gnu.each",
                "breadth.acacia-editor",
                "breadth.acacia-tool",
                "fast.workspace-check",
            ]
            .map(str::to_owned)
            .to_vec(),
            unowned: Vec::new(),
            unbuilt: Vec::new(),
        }
    );
    // acacia-editor reaches acacia-core only through acacia-ui.
    assert_eq!(
        covered(&["crates/acacia-core/src/lib.rs"]).steps,
        [
            "breadth.acacia-core",
            "breadth.acacia-ui",
            "feature-coverage.acacia-ui.x86_64-unknown-linux-gnu.each",
            "fast.workspace-check",
        ]
    );
}

#[test]
fn a_dependent_whose_tests_alone_use_the_change_is_checked_only_by_steps_that_build_its_tests() {
    let steps = covered(&["crates/acacia-ui/src/lib.rs"]).steps;
    assert!(steps.contains(&"breadth.acacia-tool".to_owned()), "{steps:?}");
    assert!(!steps.contains(&"fast.tool-run".to_owned()), "{steps:?}");
    // A change to the member itself checks every step that builds it.
    assert_eq!(
        covered(&["crates/acacia-tool/src/main.rs"]).steps,
        ["breadth.acacia-tool", "fast.tool-run", "fast.workspace-check"]
    );
}

#[test]
fn a_path_no_member_or_project_holds_is_named_and_selects_nothing() {
    assert_eq!(
        covered(&["dotnet/coverlet.runsettings", ".config/just/run-steps"]),
        Covering {
            steps: Vec::new(),
            unowned: ids(&["dotnet/coverlet.runsettings", ".config/just/run-steps"]),
            unbuilt: Vec::new(),
        }
    );
}

#[test]
fn a_change_to_a_project_selects_the_steps_that_reach_it() {
    // A crate fixture the engine tests link: the member's steps, then the
    // project's.
    assert_eq!(
        covered(&["crates/acacia-ui/tests/fixtures/clip.json"]),
        Covering {
            steps: ids(&[
                "breadth.acacia-ui",
                "feature-coverage.acacia-ui.x86_64-unknown-linux-gnu.each",
                "breadth.acacia-editor",
                "breadth.acacia-tool",
                "fast.workspace-check",
                "fast.engine-tests",
            ]),
            unowned: Vec::new(),
            unbuilt: Vec::new(),
        }
    );
    // An engine source: every step that builds the engine or a project that
    // references it.
    assert_eq!(
        covered(&["dotnet/Engine/Acacia.cs"]).steps,
        ["coreclr.engine-build", "fast.engine-tests"]
    );
    assert_eq!(
        covered(&["dotnet/Engine/Tests/EngineTests.cs"]).steps,
        ["fast.engine-tests"]
    );
}

#[test]
fn a_path_only_an_unbuilt_project_holds_is_named() {
    assert_eq!(
        covered(&["dotnet/Bench/Program.cs", "dotnet/Engine/Acacia.cs"]),
        Covering {
            steps: ids(&["coreclr.engine-build", "fast.engine-tests"]),
            unowned: Vec::new(),
            unbuilt: ids(&["dotnet/Bench/Program.cs"]),
        }
    );
    // A path an unbuilt project holds beside one some step builds is built.
    assert_eq!(covered(&["Directory.Build.props"]).unbuilt, Vec::<String>::new());
}

#[test]
fn the_tracked_projects_parse_and_hold_the_engine_and_shared_sources() {
    let root = acacia_dev_support::workspace_root().unwrap();
    let metadata = acacia_dev_support::workspace_metadata(&root).unwrap();
    let members = members(&root, &metadata).unwrap();
    let projects = managed::projects(&root, &members).unwrap();
    let held = |path: &str| managed::holders(&projects, path);
    assert_eq!(
        held("dotnet/Acacia/Engine/Acacia.cs"),
        BTreeSet::from(["Acacia.Engine"])
    );
    assert_eq!(
        held("dotnet/Acacia/Shared/AcaciaNaming.cs"),
        BTreeSet::from(["Acacia.Engine", "Acacia.SourceGenerator", "Acacia.Weaver"])
    );
    assert_eq!(
        held("crates/acacia-tween/tests/fixtures/clip.json"),
        BTreeSet::from(["Acacia.Engine.Tests"])
    );
    // A project a member holds is the member's.
    assert!(
        projects.iter().all(|project| project.name != "TestAssembly"),
        "{projects:?}"
    );
    let steps = catalog_steps(&root).unwrap();
    let by_id = steps
        .iter()
        .map(|step| (step.id.as_str(), step))
        .collect::<BTreeMap<_, _>>();
    let engine_tests = by_id["fast.dotnet-engine-tests"];
    assert!(
        managed::reach(engine_tests, &by_id, &projects).contains("Acacia.Engine.Tests"),
        "{:?}",
        managed::reach(engine_tests, &by_id, &projects)
    );
}

#[test]
fn a_step_whose_cargo_command_cannot_be_read_fails_the_selection() {
    let mut steps = steps();
    steps.push(catalog_step(
        "named.manifest",
        None,
        &["cargo", "test", "--manifest-path", "x/Cargo.toml"],
    ));
    let error = covering(
        &steps,
        &fixture_members(),
        &fixture_dependents(),
        &fixture_projects(),
        &["crates/acacia-ui/src/lib.rs".to_owned()],
    )
    .unwrap_err();
    assert!(
        matches!(error, CoveringError::StepManifestPathWithoutPackage { ref step_id } if step_id == "named.manifest"),
        "{error}"
    );
}

#[test]
fn the_workspace_dependents_say_what_of_them_uses_the_member() {
    let root = acacia_dev_support::workspace_root().unwrap();
    let metadata = acacia_dev_support::workspace_metadata(&root).unwrap();
    let dependents = dependents(&metadata);
    let catalog = &dependents["acacia-dev-catalog"];
    // Normal dependencies.
    assert_eq!(catalog.get("acacia-dev-formal"), Some(&Use::Code));
    assert_eq!(catalog.get("acacia-dev-check"), Some(&Use::Code));
    // A dev-dependency: this crate's tests use the catalog, its code does not.
    assert_eq!(catalog.get("acacia-dev-policy"), Some(&Use::Tests));
    let members = members(&root, &metadata).unwrap();
    assert_eq!(
        owner(&members, Path::new("crates/acacia-dev-catalog/src/covering.rs")),
        Some("acacia-dev-catalog")
    );
}

#[test]
fn a_changed_cargo_manifest_or_lockfile_selects_the_policy_tests() {
    let steps = vec![
        catalog_step(
            "breadth.acacia-core",
            Some("libtest"),
            &["cargo", "test", "-p", "acacia-core"],
        ),
        catalog_step(
            "fast.dev-tests-policy",
            Some("libtest"),
            &["cargo", "test", "-p", "acacia-dev-policy"],
        ),
    ];
    let covered = |paths: &[&str]| {
        let paths = paths.iter().map(|path| (*path).to_owned()).collect::<Vec<_>>();
        covering(
            &steps,
            &fixture_members(),
            &fixture_dependents(),
            &fixture_projects(),
            &paths,
        )
        .unwrap()
        .steps
    };
    assert_eq!(
        covered(&["crates/acacia-tool/Cargo.toml"]),
        ids(&["fast.dev-tests-policy"])
    );
    assert_eq!(covered(&["Cargo.lock"]), ids(&["fast.dev-tests-policy"]));
    assert_eq!(covered(&["crates/acacia-tool/src/lib.rs"]), Vec::<String>::new());
}
