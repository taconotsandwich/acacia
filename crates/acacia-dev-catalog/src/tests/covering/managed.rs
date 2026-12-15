use std::{fs, process::Command};

use super::*;
use crate::test_support::catalog_step;

/// Writes `files` under a new folder and returns it.
fn tree(files: &[(&str, &str)]) -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    for (path, text) in files {
        let path = root.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    root
}

/// An engine library that imports its sources, a test project that links
/// crate fixtures and a glob of engine sources, a weaver executable the
/// engine references, the weaver's tests, an SDK library and a benchmark
/// executable.
const FIXTURE: &[(&str, &str)] = &[
    (
        "dotnet/Engine/Acacia.Engine.csproj",
        r#"<Project Sdk="Microsoft.NET.Sdk">
  <Import Project="Acacia.Engine.Sources.props" />
  <Import Project="Sdk.props" Sdk="Microsoft.NET.Sdk" />
  <Import Project="$(MSBuildThisFileDirectory)Generated.props" />
  <ItemGroup>
    <ProjectReference Include="..\Weaver\Acacia.Weaver.csproj" ReferenceOutputAssembly="false" />
    <ProjectReference Include="$(GeneratorProject)" />
  </ItemGroup>
</Project>"#,
    ),
    (
        "dotnet/Engine/Acacia.Engine.Sources.props",
        r#"<Project>
  <Import Project="../Shared/Build/Shared.props" />
  <ItemGroup>
    <Compile Include="Acacia.cs" />
    <Compile Include="../Shared/Naming.cs" Link="Shared/Naming.cs" />
  </ItemGroup>
</Project>"#,
    ),
    (
        "dotnet/Shared/Build/Shared.props",
        r#"<Project>
  <Import Project="Shared.props" />
  <ItemGroup>
    <AdditionalFiles Include="../Data/Keys.txt" />
  </ItemGroup>
</Project>"#,
    ),
    (
        "dotnet/Engine/Tests/Acacia.Engine.Tests.csproj",
        r#"<Project Sdk="Microsoft.NET.Sdk">
  <PropertyGroup>
    <OutputType>Exe</OutputType>
    <IsTestProject>true</IsTestProject>
  </PropertyGroup>
  <ItemGroup>
    <ProjectReference Include="../Acacia.Engine.csproj" />
    <None Update="Fixtures/*.json" CopyToOutputDirectory="PreserveNewest" />
    <None Include="../../../crates/acacia-tween/tests/fixtures/clip.json; ../Timeline/*.cs"
          Link="Fixtures/%(Filename)%(Extension)" />
    <EmbeddedResource Include="../$(SolutionDir)Generated.json" />
    <Content Include="../../@(Extra)" />
  </ItemGroup>
</Project>"#,
    ),
    (
        "dotnet/Weaver/Acacia.Weaver.csproj",
        r#"<Project Sdk="Microsoft.NET.Sdk">
  <PropertyGroup>
    <OutputType>Exe</OutputType>
  </PropertyGroup>
  <ItemGroup>
    <Compile Include="../Shared/Naming.cs" />
  </ItemGroup>
</Project>"#,
    ),
    (
        "dotnet/Weaver/Tests/WeaverTests.csproj",
        r#"<Project Sdk="Microsoft.NET.Sdk">
  <PropertyGroup>
    <IsTestProject> True </IsTestProject>
  </PropertyGroup>
  <ItemGroup>
    <ProjectReference Include="../Acacia.Weaver.csproj" />
  </ItemGroup>
</Project>"#,
    ),
    (
        "dotnet/Sdk/Acacia.Sdk.csproj",
        r#"<Project Sdk="Microsoft.NET.Sdk">
  <PropertyGroup>
    <OutputType>Library</OutputType>
    <IsTestProject>false</IsTestProject>
  </PropertyGroup>
</Project>"#,
    ),
    (
        "dotnet/Bench/Acacia.Bench.csproj",
        r#"<Project Sdk="Microsoft.NET.Sdk">
  <PropertyGroup>
    <OutputType>winexe</OutputType>
  </PropertyGroup>
  <ItemGroup>
    <ProjectReference Include="../Engine/Acacia.Engine.csproj" />
  </ItemGroup>
</Project>"#,
    ),
];

fn fixture_projects() -> Vec<Project> {
    let root = tree(FIXTURE);
    let files = FIXTURE
        .iter()
        .map(|(path, _)| (*path).to_owned())
        .filter(|path| path.ends_with(".csproj"))
        .collect::<Vec<_>>();
    parse_projects(root.path(), &files).unwrap()
}

fn names<'a>(names: &[&'a str]) -> BTreeSet<&'a str> {
    names.iter().copied().collect()
}

fn holding(path: &str) -> BTreeSet<String> {
    holders(&fixture_projects(), path)
        .into_iter()
        .map(str::to_owned)
        .collect()
}

fn owned_names(list: &[&str]) -> BTreeSet<String> {
    list.iter().map(|name| (*name).to_owned()).collect()
}

fn git(root: &Path, args: &[&str]) {
    let output = Command::new("git").current_dir(root).args(args).output().unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn a_csproj_no_member_holds_is_a_project_named_by_its_file() {
    let project = r#"<Project Sdk="Microsoft.NET.Sdk" />"#;
    let root = tree(&[
        ("crates/acacia-tool/tests/fixtures/Fixture/Fixture.csproj", project),
        ("dotnet/App/Acacia.App.csproj", project),
        ("dotnet/Loose/Loose.csproj", project),
    ]);
    git(root.path(), &["init", "-q"]);
    git(
        root.path(),
        &[
            "add",
            "crates/acacia-tool/tests/fixtures/Fixture/Fixture.csproj",
            "dotnet/App/Acacia.App.csproj",
        ],
    );
    let members = [(PathBuf::from("crates/acacia-tool"), "acacia-tool".to_owned())];
    // The member's fixture and the untracked project are not projects.
    assert_eq!(
        projects(root.path(), &members).unwrap(),
        [Project {
            name: "Acacia.App".to_owned(),
            folder: PathBuf::from("dotnet/App"),
            links: Vec::new(),
            references: Vec::new(),
            library: true,
        }]
    );
}

#[test]
fn two_projects_with_one_name_are_refused() {
    let project = r#"<Project Sdk="Microsoft.NET.Sdk" />"#;
    let root = tree(&[("a/App.csproj", project), ("b/App.csproj", project)]);
    let error = parse_projects(root.path(), &["a/App.csproj".to_owned(), "b/App.csproj".to_owned()]).unwrap_err();
    assert!(matches!(error, ManagedProjectError::DuplicateProject { ref name } if name == "App"));
    assert_eq!(error.to_string(), "two C# projects are named App");
}

#[test]
fn a_project_that_cannot_be_read_or_parsed_or_imports_from_above_the_root_fails() {
    let root = tree(&[
        ("Broken/Broken.csproj", "<Project>"),
        (
            "Climbing/Climbing.csproj",
            r#"<Project><Import Project="../../x.props" /></Project>"#,
        ),
        (
            "Missing/Missing.csproj",
            r#"<Project><Import Project="Missing.props" /></Project>"#,
        ),
    ]);
    let parse = |file: &str| parse_projects(root.path(), &[file.to_owned()]).unwrap_err();
    assert!(matches!(
        parse("Broken/Broken.csproj"),
        ManagedProjectError::ParseProject { ref file, .. } if file == "Broken/Broken.csproj"
    ));
    let climbing = parse("Climbing/Climbing.csproj");
    assert!(matches!(
        climbing,
        ManagedProjectError::ImportOutsideRoot { ref file, ref import }
            if file == "Climbing/Climbing.csproj" && import == "../../x.props"
    ));
    assert_eq!(
        climbing.to_string(),
        "Climbing/Climbing.csproj imports ../../x.props from outside the root"
    );
    assert!(matches!(
        parse("Missing/Missing.csproj"),
        ManagedProjectError::ReadProject { ref file, .. } if file == "Missing/Missing.props"
    ));
    assert!(matches!(
        parse("Absent/Absent.csproj"),
        ManagedProjectError::ReadProject { ref file, .. } if file == "Absent/Absent.csproj"
    ));
}

#[test]
fn the_innermost_project_holds_a_path_in_its_folder() {
    assert_eq!(holding("dotnet/Engine/Acacia.cs"), owned_names(&["Acacia.Engine"]));
    assert_eq!(
        holding("dotnet/Engine/Tests/Fixtures/a.json"),
        owned_names(&["Acacia.Engine.Tests"])
    );
    assert_eq!(
        holding("dotnet/Weaver/Tests/WeaverTests.csproj"),
        owned_names(&["WeaverTests"])
    );
    // Folders match by whole components, not by text.
    assert_eq!(holding("dotnet/EngineTools/Tool.cs"), BTreeSet::new());
    assert_eq!(holding("dotnet/coverlet.runsettings"), BTreeSet::new());
}

#[test]
fn a_project_holds_the_files_its_items_and_imports_link_from_outside_its_folder() {
    let engine = fixture_projects()
        .into_iter()
        .find(|project| project.name == "Acacia.Engine")
        .unwrap();
    assert_eq!(
        engine,
        Project {
            name: "Acacia.Engine".to_owned(),
            folder: PathBuf::from("dotnet/Engine"),
            links: vec![
                "dotnet/Shared/Build/Shared.props".to_owned(),
                "dotnet/Data/Keys.txt".to_owned(),
                "dotnet/Shared/Naming.cs".to_owned(),
            ],
            references: vec!["Acacia.Weaver".to_owned()],
            library: true,
        }
    );
    // A linked source, held by every project that compiles it.
    assert_eq!(
        holding("dotnet/Shared/Naming.cs"),
        owned_names(&["Acacia.Engine", "Acacia.Weaver"])
    );
    // A file an imported file imports, and an item there: item paths are
    // relative to the project's folder, import paths to the importing file's.
    assert_eq!(
        holding("dotnet/Shared/Build/Shared.props"),
        owned_names(&["Acacia.Engine"])
    );
    assert_eq!(holding("dotnet/Data/Keys.txt"), owned_names(&["Acacia.Engine"]));
    assert_eq!(holding("dotnet/Shared/Data/Keys.txt"), BTreeSet::new());
    // A crate fixture and a glob, from one `;`-separated include.
    assert_eq!(
        holding("crates/acacia-tween/tests/fixtures/clip.json"),
        owned_names(&["Acacia.Engine.Tests"])
    );
    assert_eq!(
        holding("dotnet/Engine/Timeline/Clip.cs"),
        owned_names(&["Acacia.Engine", "Acacia.Engine.Tests"])
    );
    // `*` matches within one segment only.
    assert_eq!(
        holding("dotnet/Engine/Timeline/Tracks/Track.cs"),
        owned_names(&["Acacia.Engine"])
    );
    assert_eq!(
        holding("dotnet/Engine/Timeline/Clip.json"),
        owned_names(&["Acacia.Engine"])
    );
    // Expanded includes name no file.
    let tests = fixture_projects()
        .into_iter()
        .find(|project| project.name == "Acacia.Engine.Tests")
        .unwrap();
    assert_eq!(
        tests.links,
        [
            "crates/acacia-tween/tests/fixtures/clip.json",
            "dotnet/Engine/Timeline/*.cs"
        ]
    );
}

#[test]
fn a_glob_matches_any_text_where_its_star_stands() {
    let projects = [Project {
        name: "Glob".to_owned(),
        folder: PathBuf::from("dotnet/Glob"),
        links: vec!["data/*-v*.json".to_owned(), "data/é*".to_owned()],
        references: Vec::new(),
        library: true,
    }];
    let held = |path: &str| !holders(&projects, path).is_empty();
    assert!(held("data/clip-v2.json"));
    assert!(held("data/-v.json"));
    assert!(held("data/a-b-v1-v2.json"));
    assert!(!held("data/clip-v2.jsonx"));
    assert!(!held("data/clipv2.json"));
    assert!(!held("data/x/clip-v2.json"));
    assert!(held("data/éclair"));
    assert!(!held("data/eclair"));
}

#[test]
fn msbuild_directory_files_are_held_by_every_project_at_or_below_them() {
    let every = owned_names(&[
        "Acacia.Bench",
        "Acacia.Engine",
        "Acacia.Engine.Tests",
        "Acacia.Sdk",
        "Acacia.Weaver",
        "WeaverTests",
    ]);
    assert_eq!(holding("Directory.Build.props"), every);
    assert_eq!(holding("global.json"), every);
    assert_eq!(
        holding("dotnet/Weaver/Directory.Build.targets"),
        owned_names(&["Acacia.Weaver", "WeaverTests"])
    );
    assert_eq!(holding("dotnet/Other/Directory.Build.props"), BTreeSet::new());
    // Another root file is no directory file.
    assert_eq!(holding("Directory.Packages.props"), BTreeSet::new());
}

fn steps_by_id(steps: &[CatalogStep]) -> BTreeMap<&str, &CatalogStep> {
    steps.iter().map(|step| (step.id.as_str(), step)).collect()
}

#[test]
fn a_dotnet_step_reaches_its_project_and_every_project_it_references() {
    let projects = fixture_projects();
    let steps = [
        catalog_step(
            "fast.engine-tests",
            Some("dotnet"),
            &[
                "dotnet",
                "test",
                "dotnet/Engine/Tests/Acacia.Engine.Tests.csproj",
                "--nologo",
            ],
        ),
        catalog_step(
            "fast.weaver-tests",
            Some("dotnet"),
            &[
                "dotnet",
                "build",
                "--nologo",
                "./dotnet/Weaver/Tests/WeaverTests.csproj",
            ],
        ),
        catalog_step(
            "fast.run",
            None,
            &["dotnet", "run", "--project", "dotnet/Bench/Acacia.Bench.csproj"],
        ),
        catalog_step("fast.restore", None, &["dotnet", "tool", "restore"]),
        catalog_step("fast.other", None, &["dotnet", "build", "dotnet/Other/Other.csproj"]),
    ];
    let by_id = steps_by_id(&steps);
    let reach_of = |index: usize| reach(&steps[index], &by_id, &projects);
    assert_eq!(
        reach_of(0),
        names(&["Acacia.Engine", "Acacia.Engine.Tests", "Acacia.Weaver"])
    );
    assert_eq!(reach_of(1), names(&["Acacia.Weaver", "WeaverTests"]));
    assert_eq!(reach_of(2), BTreeSet::new());
    assert_eq!(reach_of(3), BTreeSet::new());
    assert_eq!(reach_of(4), BTreeSet::new());
}

#[test]
fn a_step_reaches_what_its_producers_reach() {
    let projects = fixture_projects();
    let mut consumer = catalog_step("fast.editor-ui", Some("libtest"), &["cargo", "test", "-p", "acacia-ui"]);
    consumer.dependencies = vec!["editor.declarations".to_owned(), "named.absent".to_owned()];
    let mut producer = catalog_step(
        "editor.declarations",
        None,
        &["dotnet", "build", "dotnet/Engine/Acacia.Engine.csproj"],
    );
    producer.dependencies = vec!["fast.editor-ui".to_owned()];
    let steps = [consumer, producer];
    let by_id = steps_by_id(&steps);
    assert_eq!(
        reach(&steps[0], &by_id, &projects),
        names(&["Acacia.Engine", "Acacia.Weaver"])
    );
}

#[test]
fn a_cargo_step_that_needs_dotnet_reaches_the_libraries_and_what_they_reference() {
    let projects = fixture_projects();
    let mut step = catalog_step(
        "breadth.acacia-script-cs",
        Some("libtest"),
        &["cargo", "test", "-p", "acacia-script-cs"],
    );
    step.needs = vec!["dotnet".to_owned()];
    let steps = [step];
    // Test projects and executables stay out; the weaver comes in through
    // the engine's reference.
    assert_eq!(
        reach(&steps[0], &steps_by_id(&steps), &projects),
        names(&["Acacia.Engine", "Acacia.Sdk", "Acacia.Weaver"])
    );
}

#[test]
fn a_cargo_step_without_dotnet_reaches_no_project() {
    let projects = fixture_projects();
    let mut script = catalog_step("fast.managed-native-ffi", None, &[".config/just/managed-native-ffi"]);
    script.needs = vec!["dotnet".to_owned()];
    let mut cargo = catalog_step(
        "breadth.acacia-ui",
        Some("libtest"),
        &["cargo", "test", "-p", "acacia-ui"],
    );
    cargo.needs = vec!["gpu".to_owned()];
    let steps = [script, cargo];
    let by_id = steps_by_id(&steps);
    // Nor does a step that needs dotnet but runs no cargo command.
    assert_eq!(reach(&steps[0], &by_id, &projects), BTreeSet::new());
    assert_eq!(reach(&steps[1], &by_id, &projects), BTreeSet::new());
}
