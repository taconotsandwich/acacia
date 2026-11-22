//! C# editor fixtures built against the managed editor this tree builds, for
//! the tests of this crate and of the crates that drive the editor.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use super::paths::resolve_dotnet_dir;

mod native_project;
pub use acacia_editor_manifest::refresh_native_script_manifest;
pub use native_project::build_rust_project_metadata;

/// The assembly a C# fixture is built as.
///
/// The managed document's `loadedPluginAssemblies` names the assemblies the
/// bootstrap loaded, and the Rust document names the plugins that contributed a
/// declaration. Naming the fixture assembly after the Rust fixture's plugin is
/// what lets that field take part in the declaration differential like every
/// other: the difference against the pluginless document is this one name on
/// both sides.
pub const FIXTURE_ASSEMBLY: &str = "acacia_editor_host_fixture";

/// Tests loading editor code share one process-wide managed startup session.
pub static MANAGED_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Install the overrides the test harness staged for this test process: the
/// verify recipes name the managed editor build they made through
/// `ACACIA_EDITOR_DOTNET_DIR`, the variable an editor entry point reads.
pub fn install_harness_overrides() {
    acacia_editor::project::EnvOverrides::read(|name| std::env::var_os(name)).install();
}

/// The directory the CoreCLR producer loads the managed editor from.
///
/// A test is self-sufficient: when the workspace has no managed editor the
/// host will accept, it builds one with the pinned SDK first. The workspace's
/// editor build directory is one of the places `resolve_dotnet_dir` looks, so
/// the host finds what this builds without being told.
pub fn managed_editor_dir() -> PathBuf {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        if let Some(dir) = resolve_dotnet_dir() {
            return dir;
        }

        let workspace = workspace_root();
        let editor_dir = workspace.join("target/dotnet/bin/Acacia.Editor/Debug/net10.0");
        // Either nothing is built there yet or what is built is not an editor
        // build: `Acacia.Engine`'s editor-only surface exists only under
        // `AcaciaEditor`, and the host refuses a directory whose engine assembly
        // does not carry it.
        dotnet_build(
            &workspace.join("dotnet/Acacia/Editor/Acacia.Editor.csproj"),
            &workspace,
            &["-p:AcaciaEditor=true"],
        );
        resolve_dotnet_dir().unwrap_or_else(|| {
            panic!(
                "a managed editor build must exist at {}",
                editor_dir.display()
            )
        })
    })
    .clone()
}

/// Write the C# fixture project and its `sources` (file name, C# text) into
/// `directory`, build it, and return its dll.
///
/// The project references the built editor assemblies directly rather than the
/// editor's csproj: a fixture runs against the editor the host loads, and
/// referencing what is already built keeps the fixture build to one small
/// assembly with nothing to restore.
pub fn build_fixture_assembly(
    dotnet_dir: &Path,
    directory: &Path,
    sources: &[(&str, &str)],
) -> PathBuf {
    let project = directory.join("fixture.csproj");
    write(&project, &fixture_project(dotnet_dir));
    for (name, source) in sources {
        write(&directory.join(name), source);
    }

    dotnet_build(&project, directory, &[]);

    let assembly = directory.join(format!("bin/Debug/net10.0/{FIXTURE_ASSEMBLY}.dll"));
    assert!(
        assembly.is_file(),
        "the C# fixture build must produce {}",
        assembly.display()
    );
    assembly
}

/// The fixture's csproj: every `Acacia.*` assembly of the managed editor at
/// `dotnet_dir` as a reference, and the source generator this tree builds.
pub fn fixture_project(dotnet_dir: &Path) -> String {
    let mut references: Vec<String> = std::fs::read_dir(dotnet_dir)
        .expect("read the managed editor directory")
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension().is_some_and(|extension| extension == "dll")
                && path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.starts_with("Acacia."))
        })
        .map(|path| {
            let name = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .expect("managed assembly names are UTF-8")
                .to_string();
            format!(
                "    <Reference Include=\"{name}\">\n      \
                 <HintPath>{}</HintPath>\n      \
                 <Private>false</Private>\n    </Reference>",
                path.display()
            )
        })
        .collect();
    references.sort();

    format!(
        "<Project Sdk=\"Microsoft.NET.Sdk\">\n  <PropertyGroup>\n    \
         <TargetFramework>net10.0</TargetFramework>\n    \
         <AssemblyName>{FIXTURE_ASSEMBLY}</AssemblyName>\n    \
         <RootNamespace>AcaciaEditorHostFixture</RootNamespace>\n    \
         <Nullable>enable</Nullable>\n    \
         <ImplicitUsings>enable</ImplicitUsings>\n    \
         <GenerateDocumentationFile>false</GenerateDocumentationFile>\n  \
         </PropertyGroup>\n  <ItemGroup>\n{}\n    <Analyzer Include=\"{}\" />\n  </ItemGroup>\n</Project>\n",
        references.join("\n"),
        source_generator_dll().display()
    )
}

/// The source generator the harness staged, or built for a standalone test.
/// Nextest gives each test a process, so a process-local cache alone still
/// starts MSBuild for every fixture even when the generator is current.
fn source_generator_dll() -> PathBuf {
    static DLL: OnceLock<PathBuf> = OnceLock::new();
    DLL.get_or_init(|| {
        if let Some(path) = std::env::var_os("ACACIA_EDITOR_SOURCE_GENERATOR_PATH") {
            let dll = PathBuf::from(path);
            assert!(dll.is_file(), "the staged source generator must exist: {}", dll.display());
            return dll;
        }
        let workspace = workspace_root();
        dotnet_build(
            &workspace.join("dotnet/Acacia/SourceGenerator/Acacia.SourceGenerator.csproj"),
            &workspace,
            &[],
        );
        let dll = workspace
            .join("target/dotnet/bin/Acacia.SourceGenerator/Debug/netstandard2.0/Acacia.SourceGenerator.dll");
        assert!(
            dll.is_file(),
            "the source generator build must produce {}",
            dll.display()
        );
        dll
    })
    .clone()
}

/// Build `project` in Debug with the pinned SDK, failing with its output.
pub fn dotnet_build(project: &Path, working_directory: &Path, properties: &[&str]) {
    // Fixtures use the same installed SDK as the managed-declaration recipe.
    // Pin scratch projects too: their directory is outside global.json discovery.
    if working_directory != workspace_root() {
        write(
            &working_directory.join("global.json"),
            acacia_scripting_build::pinned_global_json(),
        );
    }
    let output = Command::new("dotnet")
        .current_dir(working_directory)
        .arg("build")
        .arg(project)
        .args(["-c", "Debug", "--nologo"])
        .args(properties)
        .env("MSBUILDDISABLENODEREUSE", "1")
        .env("DOTNET_CLI_USE_MSBUILD_SERVER", "0")
        .env("UseSharedCompilation", "false")
        .env("DOTNET_CLI_UI_LANGUAGE", "en-US")
        .output()
        .expect("run the pinned dotnet CLI");
    assert!(
        output.status.success(),
        "building {} failed ({}):\n{}\n{}",
        project.display(),
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("the crate directory sits two levels under the workspace root")
        .to_path_buf()
}

/// Write a fixture file, failing with its path.
pub fn write(path: &Path, contents: &str) {
    std::fs::write(path, contents)
        .unwrap_or_else(|error| panic!("write {}: {error}", path.display()));
}
