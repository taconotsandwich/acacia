//! C# test steps under a profile whose build compiles only some of the tests.

use std::{collections::BTreeSet, fs};

use tempfile::TempDir;

use super::*;
use crate::{
    engine_profile::dotnet_tests::{Declarations, FilterTerm, filter_terms},
    step_catalog::{CatalogStep, full_catalog_steps},
    test_support::fixture_inventory,
};

const ENGINE_TESTS: &str = "dotnet/Acacia/Engine/Tests/Acacia.Engine.Tests.csproj";

const CATALOG: &str = r#"
[[projects]]
project = "dotnet/Acacia/Engine/Acacia.Engine.csproj"
excluded_directories = []
groups = []

[[projects]]
project = "dotnet/Acacia/Editor/Acacia.Editor.csproj"
excluded_directories = []
groups = []

[[projects]]
project = "dotnet/Acacia/Editor/Tests/Acacia.Editor.Tests.csproj"
excluded_directories = []
groups = []

[[projects]]
project = "dotnet/Acacia/Testing/Tests/Acacia.Testing.Tests.csproj"
excluded_directories = []
groups = []

[[projects]]
project = "dotnet/Acacia/Weaver/Tests/WeaverTests.csproj"
excluded_directories = []
groups = []

[[projects]]
project = "dotnet/Acacia/Engine/Tests/Acacia.Engine.Tests.csproj"
excluded_directories = []

[[projects.groups]]
requirements = []
files = ["SpriteTests.cs"]

[[projects.groups]]
requirements = [["acacia-tweening"]]
files = ["SpriteTests.Tweened.cs", "TweenTests.cs"]
"#;

/// A workspace whose engine tests are one common source and two that need
/// `acacia-tweening`.
fn workspace() -> TempDir {
    let root = tempfile::tempdir().unwrap();
    let write = |path: &str, text: &str| {
        let path = root.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    write(acacia_engine_packages::managed_sources::CATALOG_PATH, CATALOG);
    for (file, class, test) in [
        ("SpriteTests.cs", "SpriteTests", "PlaysOnce"),
        ("SpriteTests.Tweened.cs", "SpriteTests", "FadesOut"),
        ("TweenTests.cs", "TweenTests", "Completes"),
    ] {
        write(
            &format!("dotnet/Acacia/Engine/Tests/{file}"),
            &format!(
                "namespace Acacia.Engine.Tests;\n\n// Not a Tween.\npublic partial class {class}\n{{\n    \
                 [Fact]\n    public void {test}()\n    {{\n    }}\n}}\n"
            ),
        );
    }
    root
}

fn engine_tests(arguments: &[&str]) -> CatalogStep {
    let command = [&["dotnet", "test", ENGINE_TESTS], arguments].concat();
    catalog_step("fixture.dotnet", Some("dotnet"), &command)
}

fn left_out(root: &Path, step: &CatalogStep, packages: &[&str]) -> Option<String> {
    let profile = resolve_editor_engine_packages(packages.iter().copied()).unwrap();
    let mut steps = [step.clone()];
    apply_to_steps(&mut steps, root, &fixture_inventory(Vec::new()), &profile).unwrap();
    assert!(!steps[0].rewritten);
    steps[0].left_out_reason.clone()
}

#[test]
fn a_dotnet_step_is_left_out_when_the_profile_builds_none_of_its_tests() {
    let root = workspace();
    let outside = Some(OUTSIDE_PROFILE_REASON.to_owned());
    for filter in [
        "FullyQualifiedName~Tween",
        "FullyQualifiedName~tweentests.",
        "FullyQualifiedName=Acacia.Engine.Tests.TweenTests.Completes",
        "FullyQualifiedName~SpriteTests.FadesOut",
        "FullyQualifiedName~TweenTests|FullyQualifiedName~FadesOut",
    ] {
        let property = format!("-p:VSTestTestCaseFilter={filter}");
        for arguments in [
            vec!["--filter", filter],
            vec![property.as_str()],
            vec!["--filter", filter, property.as_str()],
        ] {
            let step = engine_tests(&arguments);
            assert_eq!(left_out(root.path(), &step, &[]), outside, "{arguments:?}");
            assert_eq!(
                left_out(root.path(), &step, &["acacia-tweening"]),
                None,
                "{arguments:?}"
            );
        }
    }
}

#[test]
fn a_dotnet_step_runs_when_the_profile_builds_any_of_its_tests() {
    let root = workspace();
    for filter in [
        "FullyQualifiedName~SpriteTests",
        "FullyQualifiedName~TweenTests|FullyQualifiedName~PlaysOnce",
        "FullyQualifiedName=Acacia.Engine.Tests.SpriteTests.PlaysOnce",
    ] {
        let step = engine_tests(&["--filter", filter]);
        assert_eq!(left_out(root.path(), &step, &[]), None, "{filter}");
    }
}

#[test]
fn a_dotnet_step_whose_tests_cannot_be_told_runs() {
    let root = workspace();
    for arguments in [
        &[][..],
        &["-p:VSTestTestCaseFilter="],
        &["--filter", "FullyQualifiedName~TwenTests"],
        &["--filter", "FullyQualifiedName=TweenTests"],
        &["--filter", "FullyQualifiedName!=TweenTests"],
        &["--filter", "FullyQualifiedName~TweenTests&FullyQualifiedName~Completes"],
        &["--filter", "FullyQualifiedName~TweenTests|Category=Slow"],
        &[
            "--filter",
            "FullyQualifiedName~TweenTests",
            "-p:VSTestTestCaseFilter=FullyQualifiedName~FadesOut",
        ],
        &[
            "--filter",
            "FullyQualifiedName~TweenTests",
            "-p:AcaciaEnginePackageDefines=",
        ],
    ] {
        assert_eq!(
            left_out(root.path(), &engine_tests(arguments), &[]),
            None,
            "{arguments:?}"
        );
    }

    let filter = ["--filter", "FullyQualifiedName~TweenTests"];
    let mut unset = engine_tests(&filter);
    unset.unset = owned(&["AcaciaEnginePackageDefines"]);
    assert_eq!(left_out(root.path(), &unset, &[]), None);
    let mut set = engine_tests(&filter);
    set.env = BTreeMap::from([(
        "AcaciaEnginePackageDefines".to_owned(),
        EnvValue::Literal("ACACIA_ENGINE_PACKAGE_ACACIA_TWEENING".to_owned()),
    )]);
    assert_eq!(left_out(root.path(), &set, &[]), None);

    for command in [
        ["dotnet", "build", ENGINE_TESTS, filter[0], filter[1]],
        ["other", "test", ENGINE_TESTS, filter[0], filter[1]],
        [
            "dotnet",
            "test",
            "dotnet/Acacia/Analyzers/Tests/Acacia.Analyzers.Tests.csproj",
            filter[0],
            filter[1],
        ],
    ] {
        let step = catalog_step("fixture.dotnet", Some("dotnet"), &command);
        assert_eq!(left_out(root.path(), &step, &[]), None, "{command:?}");
    }
}

#[test]
fn a_missing_test_source_or_source_catalog_is_an_error() {
    let root = workspace();
    let profile = bundled("core");
    let inventory = fixture_inventory(Vec::new());
    let mut steps = [engine_tests(&["--filter", "FullyQualifiedName~Tween"])];
    let source = root.path().join("dotnet/Acacia/Engine/Tests/TweenTests.cs");
    fs::remove_file(&source).unwrap();
    let error = apply_to_steps(&mut steps, root.path(), &inventory, &profile).unwrap_err();
    assert!(matches!(&error, EngineProfileError::ReadDotnetSource { path, .. } if *path == source));
    assert!(error.to_string().contains("TweenTests.cs"));

    let empty = tempfile::tempdir().unwrap();
    let error = apply_to_steps(&mut steps, empty.path(), &inventory, &profile).unwrap_err();
    assert!(matches!(error, EngineProfileError::ManagedSources(_)));
}

#[test]
fn the_core_profile_leaves_out_the_workspace_steps_whose_tests_it_does_not_build() {
    let root = acacia_dev_support::workspace_root().unwrap();
    let mut steps = full_catalog_steps(&root).unwrap();
    steps.retain(|step| step.kind.as_deref() == Some("dotnet"));
    apply_to_steps(&mut steps, &root, &fixture_inventory(Vec::new()), &bundled("core")).unwrap();
    let reason = |id: &str| {
        let step = steps.iter().find(|step| step.id == id).unwrap();
        step.left_out_reason.as_deref()
    };
    for id in ["tween.managed", "animation.native-managed.results.sprite-tick"] {
        assert_eq!(reason(id), Some(OUTSIDE_PROFILE_REASON), "{id}");
    }
    for id in [
        "net.managed-api",
        "fast.dotnet-engine-tests",
        "fast.dotnet-analyzer-tests",
    ] {
        assert_eq!(reason(id), None, "{id}");
    }
}

#[test]
fn filter_terms_reads_names_joined_by_or() {
    let terms = |arguments: &[&str]| filter_terms(&owned(arguments));
    assert_eq!(
        terms(&["--filter", "FullyQualifiedName~Browser_|FullyQualifiedName=A.B.C"]),
        Some(vec![
            FilterTerm::Contains("browser_".to_owned()),
            FilterTerm::Is("a.b.c".to_owned()),
        ])
    );
    for filter in [
        "",
        "Tween",
        "FullyQualifiedName",
        "FullyQualifiedName~",
        "FullyQualifiedName~A|",
    ] {
        assert_eq!(terms(&["--filter", filter]), None, "{filter}");
    }
    assert_eq!(terms(&["--filter"]), None);
}

#[test]
fn declarations_are_the_namespaces_types_and_public_methods_of_a_source() {
    let source = "\
using Acacia.Engine.Tweening;
namespace Acacia.Engine.Tests.Saves;
/// <summary>A class of its own, with a public Comment().</summary>
public sealed partial class SaveTests(ITestOutputHelper output) : Fixture
{
    [Fact] public void OnOneLine() => Run();
    public static async Task<(int, int)> Returns_ATuple<T>(
        T value)
    private void Hidden() {}
    int subclass = 1;
}
";
    let names = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect::<BTreeSet<_>>();
    assert_eq!(
        Declarations::read(source),
        Declarations {
            namespaces: names(&["acacia.engine.tests.saves"]),
            types: names(&["savetests"]),
            methods: names(&["savetests", "ononeline", "run", "task", "returns_atuple"]),
        }
    );
}
