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
            &["dotnet", "build", "Acacia.Engine.csproj"],
        ),
    ]
}

fn covered(paths: &[&str]) -> Covering {
    let paths = paths.iter().map(|path| (*path).to_owned()).collect::<Vec<_>>();
    covering(&steps(), &fixture_members(), &fixture_dependents(), &paths).unwrap()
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
        ),
        Ok(members_of(&["acacia-core", "acacia-ui"], true))
    );
    assert_eq!(
        reach_of("named.run", &["cargo", "run", "-p", "acacia-tool", "--", "--tests"]),
        Ok(members_of(&["acacia-tool"], false))
    );
    assert_eq!(
        reach_of("named.build-tests", &["cargo", "build", "-p", "acacia-tool", "--tests"]),
        Ok(members_of(&["acacia-tool"], true))
    );
    assert_eq!(
        reach_of("named.all", &["cargo", "test", "--workspace"]),
        Ok(Reach::Workspace)
    );
    assert_eq!(reach_of("named.bare", &["cargo", "clippy"]), Ok(Reach::Workspace));
    assert_eq!(
        reach_of(
            "feature-coverage.acacia-ui.wasm32-unknown-unknown.each",
            &["cargo", "hack", "check"]
        ),
        Ok(members_of(&["acacia-ui"], false))
    );
    assert_eq!(
        reach_of("coreclr.engine-build", &["dotnet", "build"]),
        Ok(members_of(&[], false))
    );
    let error = reach_of("named.manifest", &["cargo", "test", "--manifest-path", "x/Cargo.toml"]).unwrap_err();
    assert!(
        error.starts_with("step `named.manifest`: read its cargo command: "),
        "{error}"
    );
}

#[test]
fn a_just_prove_step_reaches_the_code_of_the_runner_prove_builds() {
    let reach_of = |command: &[&str]| reach(&catalog_step("named.just", None, command));
    assert_eq!(
        reach_of(&["just", "prove", "mutants", "render"]),
        Ok(members_of(&["acacia-dev-check"], false))
    );
    // Other recipes and other programs naming `prove` reach no member.
    assert_eq!(reach_of(&["just", "lint", "fmt"]), Ok(members_of(&[], false)));
    assert_eq!(reach_of(&["dotnet", "prove"]), Ok(members_of(&[], false)));
}

#[test]
fn a_change_to_the_prove_runner_selects_the_mutation_score_step() {
    let root = acacia_dev_support::workspace_root().unwrap();
    let metadata = acacia_dev_support::workspace_metadata(&root).unwrap();
    let covering = covering(
        &catalog_steps(&root).unwrap(),
        &members(&root, &metadata).unwrap(),
        &dependents(&metadata),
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
fn a_path_no_member_holds_is_named_and_selects_nothing() {
    assert_eq!(
        covered(&["Directory.Build.props", ".config/just/run-steps"]),
        Covering {
            steps: Vec::new(),
            unowned: vec!["Directory.Build.props".to_owned(), ".config/just/run-steps".to_owned()],
        }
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
        &["crates/acacia-ui/src/lib.rs".to_owned()],
    )
    .unwrap_err();
    assert!(error.starts_with("step `named.manifest`: "), "{error}");
}

#[test]
fn the_workspace_dependents_say_what_of_them_uses_the_member() {
    let root = acacia_dev_support::workspace_root().unwrap();
    let metadata = acacia_dev_support::workspace_metadata(&root).unwrap();
    let dependents = dependents(&metadata);
    let catalog = &dependents["acacia-dev-catalog"];
    // A normal dependency.
    assert_eq!(catalog.get("acacia-dev-formal"), Some(&Use::Code));
    // Dev-dependencies: these crates' tests use the catalog, their code does not.
    assert_eq!(catalog.get("acacia-dev-policy"), Some(&Use::Tests));
    assert_eq!(catalog.get("acacia-dev-check"), Some(&Use::Tests));
    let members = members(&root, &metadata).unwrap();
    assert_eq!(
        owner(&members, Path::new("crates/acacia-dev-catalog/src/covering.rs")),
        Some("acacia-dev-catalog")
    );
}
