use std::collections::HashSet;
use std::hash::Hash;
use std::sync::OnceLock;

mod declared_menu_items;
#[cfg(all(
    feature = "editor-package-acacia-rendering",
    feature = "editor-package-acacia-ui"
))]
mod editor_events;
#[cfg(all(
    feature = "editor-package-acacia-rendering",
    feature = "editor-package-acacia-ui"
))]
mod live_lifecycle;
mod managed_reload;
#[cfg(all(
    feature = "editor-package-acacia-rendering",
    feature = "editor-package-acacia-ui"
))]
mod menu_state;
mod overlays;
#[cfg(all(
    feature = "editor-package-acacia-rendering",
    feature = "editor-package-acacia-ui"
))]
mod recovery;
#[cfg(all(
    feature = "editor-package-acacia-rendering",
    feature = "editor-package-acacia-ui"
))]
mod undo_scope;
mod windows;

pub(crate) static MANAGED_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

use super::*;

/// The assembly the C# fixture is built as.
///
/// The managed document's `loadedPluginAssemblies` names the assemblies the
/// bootstrap loaded, and the Rust document names the plugins that contributed a
/// declaration. Naming the fixture assembly after the Rust fixture's plugin is
/// what lets that field take part in the comparison like every other: the
/// difference against the pluginless document is this one name on both sides.
pub(super) const FIXTURE_ASSEMBLY: &str = "acacia_editor_host_fixture";

/// The C# fixture plugin, kept beside this module as real C# so it reads and
/// diffs as C#. It declares the same declarations as the Rust fixture in
/// [`super::rust_producer`].
const FIXTURE_PLUGIN_SOURCE: &str = include_str!("fixture_plugin.cs");

/// The fixture's build processor, in its own file because its namespace is what
/// the declaration's `typeName` is made of.
const FIXTURE_BUILD_PROCESSOR_SOURCE: &str = include_str!("fixture_build_processor.cs");
const FIXTURE_ASSET_POSTPROCESSOR_SOURCE: &str = include_str!("fixture_asset_postprocessor.cs");

/// The same extension declared in C# and in Rust must produce the same document.
///
/// The managed document always carries the editor's own builtin declarations,
/// so the comparison is against the difference between the document loaded with
/// the fixture assembly and the one loaded without any plugin: per kind, the
/// entries whose identity the pluginless document does not already have. That
/// difference is re-encoded through `ManagedEditorDeclarations`, the type both
/// producers decode to, so the two strings under comparison come out of one
/// serializer and any difference is a difference in the declarations.
#[test]
fn declaration_differential_the_two_producers_emit_equivalent_declarations() {
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let dotnet_dir = managed_editor_dir();
    let fixture_dir = tempfile::tempdir().expect("create the C# fixture project directory");
    let assembly = build_fixture_assembly(&dotnet_dir, fixture_dir.path(), FIXTURE_PLUGIN_SOURCE);

    let builtin = load_startup_declarations(None)
        .expect("load the managed editor's declarations without any plugin");
    let with_fixture = load_startup_declarations(Some(&assembly))
        .expect("load the managed editor's declarations with the C# fixture plugin");
    let added = added_declarations(&with_fixture, &builtin);

    assert_one_declaration_of_each_kind(&added);

    let managed_json = serde_json::to_string(&added).expect("encode the managed fixture subset");
    let rust_json = rust_fixture::document_json();

    println!("csharp: {managed_json}");
    println!("rust:   {rust_json}");
    assert!(
        managed_json == rust_json,
        "the C# and Rust producers must emit byte-equal declarations:\n{}",
        line_diff(&managed_json, &rust_json)
    );
}

/// Each kind has exactly one entry, so an empty or partial
/// difference can never pass the byte comparison by being empty on both sides.
fn assert_one_declaration_of_each_kind(added: &ManagedEditorDeclarations) {
    for (kind, count) in [
        ("windows", added.windows.len()),
        ("commands", added.commands.len()),
        ("menuItems", added.menu_items.len()),
        ("shortcuts", added.shortcuts.len()),
        ("nodeCreations", added.node_creations.len()),
        ("tools", added.tools.len()),
        ("assetActions", added.asset_actions.len()),
        ("assetPreviewProviders", added.asset_preview_providers.len()),
        ("overlays", added.overlays.len()),
        ("componentEditors", added.component_editors.len()),
        ("buildProcessors", added.build_processors.len()),
        ("assetPostprocessors", added.asset_postprocessors.len()),
        ("hooks", added.hooks.len()),
        ("gizmos", added.gizmos.len()),
        ("settingsPages", added.settings_pages.len()),
    ] {
        assert_eq!(
            count, 1,
            "the C# fixture must add exactly one `{kind}` declaration to the editor's builtins"
        );
    }

    assert_eq!(
        added.loaded_plugin_assemblies,
        vec![FIXTURE_ASSEMBLY.to_string()],
        "the fixture assembly must be the only plugin the managed document gained"
    );
}

/// The declarations `with_fixture` has and `builtin` does not, per kind, by the
/// field that identifies an entry of that kind.
fn added_declarations(
    with_fixture: &ManagedEditorDeclarations,
    builtin: &ManagedEditorDeclarations,
) -> ManagedEditorDeclarations {
    ManagedEditorDeclarations {
        windows: added(&with_fixture.windows, &builtin.windows, |entry| {
            entry.id.clone()
        }),
        commands: added(&with_fixture.commands, &builtin.commands, |entry| {
            entry.id.clone()
        }),
        menu_items: added(&with_fixture.menu_items, &builtin.menu_items, |entry| {
            (entry.path.clone(), entry.command_id.clone())
        }),
        shortcuts: added(&with_fixture.shortcuts, &builtin.shortcuts, |entry| {
            (entry.command_id.clone(), entry.shortcut.clone())
        }),
        node_creations: added(
            &with_fixture.node_creations,
            &builtin.node_creations,
            |entry| entry.id.clone(),
        ),
        tools: added(&with_fixture.tools, &builtin.tools, |entry| {
            entry.id.clone()
        }),
        asset_actions: added(
            &with_fixture.asset_actions,
            &builtin.asset_actions,
            |entry| entry.id.clone(),
        ),
        asset_preview_providers: added(
            &with_fixture.asset_preview_providers,
            &builtin.asset_preview_providers,
            |entry| entry.id.clone(),
        ),
        overlays: added(&with_fixture.overlays, &builtin.overlays, |entry| {
            entry.id.clone()
        }),
        component_editors: added(
            &with_fixture.component_editors,
            &builtin.component_editors,
            |entry| entry.component_type.clone(),
        ),
        build_processors: added(
            &with_fixture.build_processors,
            &builtin.build_processors,
            |entry| entry.type_name.clone(),
        ),
        asset_postprocessors: added(
            &with_fixture.asset_postprocessors,
            &builtin.asset_postprocessors,
            |entry| entry.type_name.clone(),
        ),
        hooks: added(&with_fixture.hooks, &builtin.hooks, |entry| {
            (
                entry.kind.clone(),
                entry.type_name.clone(),
                entry.method.clone(),
            )
        }),
        gizmos: added(&with_fixture.gizmos, &builtin.gizmos, |entry| {
            (
                entry.component.clone(),
                entry.type_name.clone(),
                entry.method.clone(),
            )
        }),
        settings_pages: added(
            &with_fixture.settings_pages,
            &builtin.settings_pages,
            |entry| entry.path.clone(),
        ),
        loaded_plugin_assemblies: added(
            &with_fixture.loaded_plugin_assemblies,
            &builtin.loaded_plugin_assemblies,
            Clone::clone,
        ),
    }
}

fn added<T: Clone, K: Eq + Hash>(
    with_fixture: &[T],
    builtin: &[T],
    identity: impl Fn(&T) -> K,
) -> Vec<T> {
    let known: HashSet<K> = builtin.iter().map(&identity).collect();
    with_fixture
        .iter()
        .filter(|entry| !known.contains(&identity(entry)))
        .cloned()
        .collect()
}

/// The two documents side by side, one pretty-printed line at a time, so a
/// failure names the field that differs instead of printing two long lines.
fn line_diff(managed: &str, rust: &str) -> String {
    let managed_document = pretty(managed);
    let rust_document = pretty(rust);
    let managed_lines: Vec<&str> = managed_document.lines().collect();
    let rust_lines: Vec<&str> = rust_document.lines().collect();

    let mut report = String::new();
    for index in 0..managed_lines.len().max(rust_lines.len()) {
        let left = managed_lines.get(index).copied().unwrap_or("<missing>");
        let right = rust_lines.get(index).copied().unwrap_or("<missing>");
        if left != right {
            report.push_str(&format!(
                "line {}:\n  csharp: {left}\n  rust:   {right}\n",
                index + 1
            ));
        }
    }
    report
}

fn pretty(json: &str) -> String {
    serde_json::from_str::<serde_json::Value>(json)
        .and_then(|value| serde_json::to_string_pretty(&value))
        .unwrap_or_else(|_| json.to_string())
}

/// The directory the CoreCLR producer loads the managed editor from.
///
/// The test is self-sufficient: when the workspace has no managed editor the
/// host will accept, it builds one with the pinned SDK first. `resolve_dotnet_dir`
/// looks under the current directory, which for a cargo test is the crate
/// directory and never the workspace root, so the workspace's build is handed to
/// the host through the environment variable that same function reads.
pub(crate) fn managed_editor_dir() -> PathBuf {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        if let Some(dir) = resolve_dotnet_dir() {
            return dir;
        }

        let workspace = workspace_root();
        let editor_dir = workspace.join("target/dotnet/bin/Acacia.Editor/Debug/net10.0");
        std::env::set_var("ACACIA_EDITOR_DOTNET_DIR", &editor_dir);
        if let Some(dir) = resolve_dotnet_dir() {
            return dir;
        }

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

/// Write the C# fixture project into `directory`, build it, and return its dll.
///
/// The project references the built editor assemblies directly rather than the
/// editor's csproj: the differential compares against the editor the host loads,
/// and referencing what is already built keeps the fixture build to one small
/// assembly with nothing to restore.
pub(crate) fn build_fixture_assembly(
    dotnet_dir: &Path,
    directory: &Path,
    plugin_source: &str,
) -> PathBuf {
    let project = directory.join("fixture.csproj");
    write(&project, &fixture_project(dotnet_dir));
    write(&directory.join("FixturePlugin.cs"), plugin_source);
    write(
        &directory.join("StripDebugSymbols.cs"),
        FIXTURE_BUILD_PROCESSOR_SOURCE,
    );
    write(
        &directory.join("GenerateThumbnails.cs"),
        FIXTURE_ASSET_POSTPROCESSOR_SOURCE,
    );

    dotnet_build(&project, directory, &[]);

    let assembly = directory.join(format!("bin/Debug/net10.0/{FIXTURE_ASSEMBLY}.dll"));
    assert!(
        assembly.is_file(),
        "the C# fixture build must produce {}",
        assembly.display()
    );
    assembly
}

pub(super) fn fixture_project(dotnet_dir: &Path) -> String {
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

/// The source generator, built once per test run so the fixture lists its
/// editor declarations through the generator this tree has, as a project
/// build does.
fn source_generator_dll() -> PathBuf {
    static DLL: OnceLock<PathBuf> = OnceLock::new();
    DLL.get_or_init(|| {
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

pub(super) fn dotnet_build(project: &Path, working_directory: &Path, properties: &[&str]) {
    let sdk = acacia_scripting_build::ensure_pinned_dotnet_sdk(&Default::default())
        .expect("the pinned .NET SDK must be available to build the C# fixture");
    let output = sdk
        .command_in(working_directory)
        .arg("build")
        .arg(project)
        .args(["-c", "Debug", "--nologo"])
        .args(properties)
        .env("MSBUILDDISABLENODEREUSE", "1")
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

pub(crate) fn write(path: &Path, contents: &str) {
    std::fs::write(path, contents)
        .unwrap_or_else(|error| panic!("write {}: {error}", path.display()));
}
