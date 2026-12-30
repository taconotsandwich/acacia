//! Preparation of the deterministic managed editor runtime and C# benchmark
//! plugin assembly for `editor_scripting_managed`.

use std::fs;
use std::path::{Path, PathBuf};

use acacia_scripting_build::{DotnetSdk, ensure_pinned_dotnet_sdk, msbuild_property_arg, pinned_global_json};

const EDITOR_ASSEMBLY: &str = "Acacia.Editor";
const PLUGIN_ASSEMBLY: &str = "acacia_editor_scripting_bench";
const PLUGIN_SOURCE: &str = include_str!("bench_plugin.cs");

/// Prepared managed editor directory holding `Acacia.Editor.dll`,
/// `Acacia.Engine.dll`, and the deterministic `Acacia.Editor.runtimeconfig.json`.
pub fn dotnet_dir(fixture: &Path) -> PathBuf {
    fixture.join("dotnet")
}

/// Prepared C# benchmark plugin assembly path inside `fixture`.
pub fn plugin_assembly(fixture: &Path) -> PathBuf {
    fixture.join("plugin").join(format!("{PLUGIN_ASSEMBLY}.dll"))
}

/// Build `Acacia.Editor` in Release with concurrent GC and tiered compilation
/// disabled, then compile the C# benchmark plugin assembly against it.
pub fn prepare(root: &Path, destination: &Path) {
    assert!(root.is_dir(), "workspace root must exist: {}", root.display());
    fs::create_dir_all(destination).expect("create managed benchmark fixture directory");
    let root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let destination = destination.canonicalize().unwrap_or_else(|_| destination.to_path_buf());

    let sdk = ensure_pinned_dotnet_sdk(&Default::default()).expect("pinned .NET SDK");
    let build_root = destination.join("build-tmp");
    if build_root.exists() {
        fs::remove_dir_all(&build_root).expect("clean stale managed benchmark build directory");
    }
    fs::create_dir_all(&build_root).expect("create managed benchmark build directory");

    let editor_project = root.join("dotnet/Acacia/Editor/Acacia.Editor.csproj");
    let output_root_prop = msbuild_property_arg("AcaciaDotnetOutputRoot", &build_root.to_string_lossy());
    run_dotnet_build(
        &sdk,
        &root,
        &editor_project,
        &["-p:AcaciaEditor=true", &output_root_prop],
    );

    let built_editor_dir = build_root.join("bin/Acacia.Editor/Release/net10.0");
    let dotnet = dotnet_dir(&destination);
    if dotnet.exists() {
        fs::remove_dir_all(&dotnet).expect("clean stale prepared dotnet directory");
    }
    copy_files(&built_editor_dir, &dotnet);

    acacia_scripting_build::retain_coreclr_runtime_config(&dotnet, Some(EDITOR_ASSEMBLY))
        .expect("retain single editor runtimeconfig");
    let hostfxr = sdk.hostfxr_path().expect("resolve pinned hostfxr");
    let version = hostfxr
        .parent()
        .and_then(Path::file_name)
        .expect("hostfxr sits under its framework version directory");
    let runtime_config = dotnet.join(format!("{EDITOR_ASSEMBLY}.runtimeconfig.json"));
    fs::write(
        &runtime_config,
        deterministic_runtime_config(&version.to_string_lossy()),
    )
    .expect("write deterministic editor runtimeconfig");
    sdk.write_hostfxr_marker(&runtime_config).expect("write hostfxr marker");
    assert!(
        acacia_engine_packages::is_editor_managed_engine_assembly(&dotnet.join("Acacia.Engine.dll")),
        "prepared Acacia.Engine.dll must carry the editor surface"
    );

    let source_generator = ensure_source_generator(&sdk, &root, &build_root, &output_root_prop);
    build_plugin(&sdk, &dotnet, &source_generator, &build_root, &destination);

    fs::remove_dir_all(&build_root).expect("remove temporary managed benchmark build files");
    assert!(dotnet.join("Acacia.Editor.dll").is_file());
    assert!(runtime_config.is_file());
    assert!(plugin_assembly(&destination).is_file());
}

fn ensure_source_generator(sdk: &DotnetSdk, root: &Path, build_root: &Path, output_root_prop: &str) -> PathBuf {
    let dll = build_root.join("bin/Acacia.SourceGenerator/Release/netstandard2.0/Acacia.SourceGenerator.dll");
    if !dll.is_file() {
        let project = root.join("dotnet/Acacia/SourceGenerator/Acacia.SourceGenerator.csproj");
        run_dotnet_build(sdk, root, &project, &[output_root_prop]);
    }
    assert!(dll.is_file(), "source generator build must produce {}", dll.display());
    dll
}

fn build_plugin(sdk: &DotnetSdk, dotnet: &Path, source_generator: &Path, build_root: &Path, destination: &Path) {
    let plugin_src = build_root.join("plugin-src");
    let plugin_out = destination.join("plugin");
    if plugin_out.exists() {
        fs::remove_dir_all(&plugin_out).expect("clean stale prepared plugin directory");
    }
    fs::create_dir_all(&plugin_src).expect("create plugin source directory");
    fs::create_dir_all(&plugin_out).expect("create plugin output directory");

    fs::write(plugin_src.join("global.json"), pinned_global_json()).expect("write plugin global.json");
    fs::write(plugin_src.join("BenchPlugin.cs"), PLUGIN_SOURCE).expect("write BenchPlugin.cs");
    let project = plugin_src.join("bench_plugin.csproj");
    fs::write(&project, plugin_csproj(dotnet, source_generator)).expect("write bench_plugin.csproj");

    let output_root_prop = msbuild_property_arg("AcaciaDotnetOutputRoot", &plugin_src.to_string_lossy());
    let out_arg = plugin_out.to_string_lossy().into_owned();
    run_dotnet_build(
        sdk,
        &plugin_src,
        &project,
        &["-p:AcaciaNamingAnalyzers=false", &output_root_prop, "-o", &out_arg],
    );
    assert!(
        plugin_assembly(destination).is_file(),
        "plugin build must produce {}",
        plugin_assembly(destination).display()
    );
}

fn plugin_csproj(dotnet: &Path, source_generator: &Path) -> String {
    let mut references: Vec<String> = fs::read_dir(dotnet)
        .expect("read prepared managed editor directory")
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension().is_some_and(|ext| ext == "dll")
                && path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.starts_with("Acacia."))
        })
        .map(|path| {
            let name = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .expect("managed assembly names are UTF-8");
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
         <AssemblyName>{PLUGIN_ASSEMBLY}</AssemblyName>\n    \
         <RootNamespace>AcaciaEditorScriptingBench</RootNamespace>\n    \
         <Nullable>enable</Nullable>\n    \
         <ImplicitUsings>enable</ImplicitUsings>\n    \
         <GenerateDocumentationFile>false</GenerateDocumentationFile>\n  \
         </PropertyGroup>\n  <ItemGroup>\n{}\n    \
         <Analyzer Include=\"{}\" />\n  </ItemGroup>\n</Project>\n",
        references.join("\n"),
        source_generator.display()
    )
}

fn run_dotnet_build(sdk: &DotnetSdk, working_dir: &Path, project: &Path, extra_args: &[&str]) {
    let output = sdk
        .command_in(working_dir)
        .arg("build")
        .arg(project)
        .args(["-c", "Release", "--nologo"])
        .args(extra_args)
        .env("MSBUILDDISABLENODEREUSE", "1")
        .env("DOTNET_CLI_USE_MSBUILD_SERVER", "0")
        .env("UseSharedCompilation", "false")
        .env("DOTNET_CLI_UI_LANGUAGE", "en-US")
        .output()
        .expect("run pinned dotnet build");
    assert!(
        output.status.success(),
        "dotnet build {} failed ({}):\n{}\n{}",
        project.display(),
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Deterministic .NET 10 runtime config disabling background GC and tiered JIT
/// recompilation so Callgrind instruction counts stay repeatable.
fn deterministic_runtime_config(version: &str) -> String {
    format!(
        r#"{{
  "runtimeOptions": {{
    "tfm": "net10.0",
    "rollForward": "Disable",
    "framework": {{ "name": "Microsoft.NETCore.App", "version": "{version}" }},
    "configProperties": {{
      "System.GC.Concurrent": false,
      "System.Runtime.TieredCompilation": false
    }}
  }}
}}
"#
    )
}

fn copy_files(source: &Path, destination: &Path) {
    fs::create_dir_all(destination).expect("create prepared directory");
    for entry in fs::read_dir(source).expect("read built output files") {
        let path = entry.expect("output entry").path();
        if path.is_file() {
            let name = path.file_name().expect("output file name");
            fs::copy(&path, destination.join(name)).expect("copy built output file");
        }
    }
}
