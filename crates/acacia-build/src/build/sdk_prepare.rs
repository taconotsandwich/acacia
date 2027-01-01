use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use acacia_asset::RuntimeRole;
use acacia_engine_packages::{engine_packages_for_role, managed_build_defines};
use acacia_paths::ManagedToolSource;
use acacia_project::{
    manifest::ProjectManifest,
    scaffold::{editor_dll_beside, resolve_entry_csproj},
};
use acacia_scripting_build::{
    DotnetSdk, DotnetSdkControl, EngineBuildSettings, lock_engine_output_root, msbuild_property_arg,
};

use super::BuildError;
use super::dotnet_command::build_failure;

/// Inputs for `acacia internal prepare-sdk`, invoked on demand by `Acacia.Sdk`
/// when a caller (such as plain `dotnet build` or an IDE) did not pre-supply
/// `AcaciaEngineAssembly`.
#[derive(Clone, Debug)]
pub struct SdkPrepareOptions {
    pub project_dir: PathBuf,
    pub configuration: String,
    pub state_dir: PathBuf,
    pub editor: bool,
    pub browser: bool,
    pub native_aot: bool,
    pub role: RuntimeRole,
    pub test_assembly: bool,
    pub standalone: bool,
}

/// Resolved managed build inputs written into `state_dir` for MSBuild to read.
#[derive(Clone, Debug)]
pub struct SdkPrepareOutput {
    pub engine_assembly: PathBuf,
    pub editor_assembly: Option<PathBuf>,
    pub testing_assembly: Option<PathBuf>,
    /// The engine library built for tests that the engine's install ships,
    /// which a test assembly's tests load in place of a player's.
    pub test_runtime: Option<PathBuf>,
    pub package_defines: String,
    pub entry_project: Option<PathBuf>,
    pub provider_layouts: Vec<PathBuf>,
}

/// Resolve project manifest metadata, ensure the woven `Acacia.Engine.dll`
/// (and optional `Acacia.Editor.dll` / `Acacia.Testing.dll`) is ready, and
/// write MSBuild state files into `options.state_dir`.
pub fn prepare_sdk(options: &SdkPrepareOptions) -> Result<SdkPrepareOutput, BuildError> {
    let engine_source_root = acacia_paths::engine_source_root();
    prepare_sdk_from(options, &ManagedToolSource::current(), &engine_source_root, || {
        Ok(acacia_paths::engine_output_root(&engine_source_root)?)
    })
}

/// [`prepare_sdk`] with the engine assemblies taken from `source`. An engine
/// it builds compiles from `engine_source_root` into the root
/// `engine_output_root` gives, which a prebuilt engine never asks for.
pub(super) fn prepare_sdk_from(
    options: &SdkPrepareOptions,
    source: &ManagedToolSource,
    engine_source_root: &Path,
    engine_output_root: impl FnOnce() -> Result<PathBuf, BuildError>,
) -> Result<SdkPrepareOutput, BuildError> {
    let project_dir = dunce::canonicalize(&options.project_dir).unwrap_or_else(|_| options.project_dir.clone());
    let has_manifest = if options.standalone {
        false
    } else {
        match acacia_project::manifest::find_project_manifest(&project_dir) {
            Ok(_) => true,
            Err(acacia_project::manifest::ManifestError::NotFound(_)) => false,
            Err(error) => return Err(error.into()),
        }
    };
    let role = options.role;

    let (package_defines, entry_project, provider_layouts) = if has_manifest {
        let manifest = ProjectManifest::load(&project_dir)?;
        let packages = manifest.resolve_engine_packages()?;
        // The editor links every enabled package; a player links its role's.
        let defines = if options.editor {
            managed_build_defines(Some(packages.enabled()), role.is_server())
        } else {
            managed_build_defines(
                Some(&engine_packages_for_role(&packages, role.is_server())),
                role.is_server(),
            )
        };
        let entry = resolve_entry_csproj(
            &project_dir.join("assets/scripts/csharp"),
            manifest.scripting.entry_assembly.as_deref(),
        )
        .ok()
        .map(|path| dunce::canonicalize(&path).unwrap_or(path));
        let layouts = if packages.contains("acacia-input") {
            collect_provider_layouts(&project_dir, &manifest)?
        } else {
            Vec::new()
        };
        (defines, entry, layouts)
    } else {
        (managed_build_defines(None, role.is_server()), None, Vec::new())
    };

    let request = EngineAssemblyRequest {
        settings: EngineBuildSettings {
            package_defines: &package_defines,
            editor: options.editor,
            browser: options.browser,
            native_aot: options.native_aot,
        },
        configuration: &options.configuration,
        test_assembly: options.test_assembly,
        control: DotnetSdkControl::default(),
    };
    let (engine_assembly, editor_assembly, testing_assembly) =
        prepare_assemblies(&request, source, engine_source_root, engine_output_root)?;
    let test_runtime = options.test_assembly.then(|| shipped_test_runtime(source)).flatten();

    let output = SdkPrepareOutput {
        engine_assembly,
        editor_assembly,
        testing_assembly,
        test_runtime,
        package_defines,
        entry_project,
        provider_layouts,
    };
    write_state_files(&options.state_dir, &output)?;
    Ok(output)
}

/// The engine assemblies one managed build compiles against: the engine
/// `settings` names, `Acacia.Editor` beside it when those are the editor's
/// settings, `Acacia.Testing` when `test_assembly` asks for it, and the
/// budget every build that makes them runs under.
pub(super) struct EngineAssemblyRequest<'a> {
    pub(super) settings: EngineBuildSettings<'a>,
    pub(super) configuration: &'a str,
    pub(super) test_assembly: bool,
    pub(super) control: DotnetSdkControl,
}

/// The engine assemblies a build compiles against. `ACACIA_ENGINE_DIR` gives
/// its prebuilt ones and nothing is built. Otherwise the engine at
/// `engine_source_root` compiles with the request's settings, the defines of
/// the role and package set, into the root `engine_output_root` gives: for a
/// player the engine its player build compiles, for an editor its editor
/// flavour, as the editor's script build compiles it. An install pairs it
/// with the editor and test assemblies it ships; a checkout builds them
/// beside it, and so does a browser build, for which the shipped ones, made
/// for a native player, are the wrong ones.
pub(super) fn prepare_assemblies(
    request: &EngineAssemblyRequest<'_>,
    source: &ManagedToolSource,
    engine_source_root: &Path,
    engine_output_root: impl FnOnce() -> Result<PathBuf, BuildError>,
) -> Result<(PathBuf, Option<PathBuf>, Option<PathBuf>), BuildError> {
    let editor = request.settings.editor;
    let shipped = match source {
        ManagedToolSource::EngineDir(dir) => {
            return resolve_prebuilt_assemblies(dir, editor, request.test_assembly)
                .ok_or_else(|| crate::error::ManagedBuildError::EngineDirMissingEngineDll { dir: dir.clone() }.into());
        }
        ManagedToolSource::Install(dir) => {
            let (_, editor, testing) = resolve_prebuilt_assemblies(dir, editor, request.test_assembly)
                .ok_or_else(|| crate::error::ManagedBuildError::BundleMissingEngineDll { dir: dir.clone() })?;
            (!request.settings.browser).then_some((editor, testing))
        }
        ManagedToolSource::Checkout => None,
    };
    build_engine_assemblies(request, engine_source_root, &engine_output_root()?, shipped)
}

/// The engine library built for tests that `source` ships beside its
/// prebuilt assemblies. A checkout ships none.
fn shipped_test_runtime(source: &ManagedToolSource) -> Option<PathBuf> {
    let dir = match source {
        ManagedToolSource::EngineDir(dir) | ManagedToolSource::Install(dir) => dir,
        ManagedToolSource::Checkout => return None,
    };
    let library = dir.join(acacia_paths::install::test_runtime_library_name());
    library.is_file().then_some(library)
}

fn resolve_prebuilt_assemblies(
    dir: &Path,
    need_editor: bool,
    need_testing: bool,
) -> Option<(PathBuf, Option<PathBuf>, Option<PathBuf>)> {
    let engine = dir.join("Acacia.Engine.dll");
    if !engine.is_file() {
        return None;
    }
    let editor = need_editor.then(|| editor_dll_beside(&engine)).flatten();
    let testing_path = dir.join("Acacia.Testing.dll");
    let testing = (need_testing && testing_path.is_file()).then_some(testing_path);
    Some((engine, editor, testing))
}

/// Build the engine, and unless `shipped` gives the editor and test
/// assemblies prebuilt, build the ones `request` asks for beside it.
fn build_engine_assemblies(
    request: &EngineAssemblyRequest<'_>,
    workspace: &Path,
    engine_output_root: &Path,
    shipped: Option<(Option<PathBuf>, Option<PathBuf>)>,
) -> Result<(PathBuf, Option<PathBuf>, Option<PathBuf>), BuildError> {
    let engine_project = workspace.join("dotnet/Acacia/Engine/Acacia.Engine.csproj");
    if !engine_project.is_file() {
        return Err(crate::error::ManagedBuildError::EngineDllNotFound.into());
    }

    let control = &request.control;
    let dotnet = acacia_scripting_build::ensure_pinned_dotnet_sdk(control)?;
    let output_root = request.settings.output_root(engine_output_root);
    let _lock = lock_engine_output_root(&output_root, control.deadline, &|| is_canceled(control))?;
    let msbuild_args = request.settings.msbuild_arguments(&output_root);
    let configuration = if request.configuration.eq_ignore_ascii_case("Release") {
        "Release"
    } else {
        "Debug"
    };
    let build = |project: &Path, extra_args: &[String]| {
        run_incremental_dotnet_build(
            &dotnet,
            workspace,
            project,
            configuration,
            &msbuild_args,
            extra_args,
            control,
        )
    };

    build(&engine_project, &[])?;
    let engine_dll = output_root
        .join("bin/Acacia.Engine")
        .join(configuration)
        .join("net10.0/Acacia.Engine.dll");
    if !engine_dll.is_file() {
        return Err(crate::error::ManagedBuildError::MissingBuildOutput {
            label: "Acacia.Engine",
            path: engine_dll,
        }
        .into());
    }
    if let Some((editor_dll, testing_dll)) = shipped {
        return Ok((engine_dll, editor_dll, testing_dll));
    }

    let editor_dll = if request.settings.editor {
        build(&workspace.join("dotnet/Acacia/Editor/Acacia.Editor.csproj"), &[])?;
        let dll = output_root
            .join("bin/Acacia.Editor")
            .join(configuration)
            .join("net10.0/Acacia.Editor.dll");
        if !dll.is_file() {
            return Err(crate::error::ManagedBuildError::MissingBuildOutput {
                label: "Acacia.Editor",
                path: dll,
            }
            .into());
        }
        Some(dll)
    } else {
        None
    };

    let testing_dll = if request.test_assembly {
        let extra = [msbuild_property_arg(
            "AcaciaTestingEngineDll",
            &engine_dll.to_string_lossy(),
        )];
        build(&workspace.join("dotnet/Acacia/Testing/Acacia.Testing.csproj"), &extra)?;
        let dll = output_root
            .join("bin/Acacia.Testing")
            .join(configuration)
            .join("net10.0/Acacia.Testing.dll");
        if !dll.is_file() {
            return Err(crate::error::ManagedBuildError::MissingBuildOutput {
                label: "Acacia.Testing",
                path: dll,
            }
            .into());
        }
        Some(dll)
    } else {
        None
    };

    Ok((engine_dll, editor_dll, testing_dll))
}

fn run_incremental_dotnet_build(
    dotnet: &DotnetSdk,
    workspace: &Path,
    project: &Path,
    configuration: &str,
    msbuild_args: &[String],
    extra_args: &[String],
    control: &DotnetSdkControl,
) -> Result<(), BuildError> {
    let mut command = dotnet.command_in(workspace);
    command
        .arg("build")
        .arg(project)
        .args(["-c", configuration, "--nologo", "-v", "quiet"])
        .args(msbuild_args)
        .args(extra_args);
    let output = acacia_process_supervisor::run_captured(
        &mut command,
        "prepare Acacia.Sdk engine",
        control.deadline,
        &|| is_canceled(control),
        &[],
    )?;
    if !output.status.success() {
        return Err(build_failure(&project.display().to_string(), &output));
    }
    Ok(())
}

/// Whether the build `control` budgets was canceled.
fn is_canceled(control: &DotnetSdkControl) -> bool {
    control
        .cancellation
        .as_ref()
        .is_some_and(|flag| flag.load(Ordering::Acquire))
}

fn collect_provider_layouts(project_dir: &Path, manifest: &ProjectManifest) -> Result<Vec<PathBuf>, BuildError> {
    let mut package_dirs = BTreeMap::<String, PathBuf>::new();
    let lockfile_path = project_dir.join("packages.lock");
    if lockfile_path.is_file() {
        let text = std::fs::read_to_string(&lockfile_path)?;
        if let Ok(lockfile) = acacia_pkg::lockfile::Lockfile::from_toml(&text) {
            let checkouts = acacia_pkg::checkout::Checkout::new(project_dir);
            for package in lockfile.packages {
                let checkout = checkouts.checkout_dir(&package.name)?;
                if checkout.is_dir() {
                    package_dirs.insert(package.name, checkout);
                }
            }
        }
    }
    if let Ok(overrides) = acacia_pkg::local_overrides::LocalOverrides::load(project_dir) {
        for (name, dependency) in &manifest.packages {
            let path = overrides
                .get(name)
                .map(Path::to_path_buf)
                .or_else(|| dependency.path.as_ref().map(PathBuf::from));
            let Some(path) = path else { continue };
            let resolved = if path.is_absolute() {
                path
            } else {
                project_dir.join(path)
            };
            if resolved.is_dir() {
                package_dirs.insert(name.clone(), resolved);
            }
        }
    }
    if package_dirs.is_empty() {
        return Ok(Vec::new());
    }
    let dirs = package_dirs.into_iter().collect::<Vec<_>>();
    let Ok(projects) = acacia_pkg::csharp::resolve_package_script_projects(&dirs) else {
        return Ok(Vec::new());
    };
    let mut layouts = BTreeSet::new();
    for project in projects {
        let Some(parent) = project.project_path.parent() else {
            continue;
        };
        let layouts_dir = parent.join("layouts");
        if layouts_dir.is_dir() {
            collect_acaciadata_files(&layouts_dir, &mut layouts)?;
        }
    }
    Ok(layouts.into_iter().collect())
}

fn collect_acaciadata_files(dir: &Path, out: &mut BTreeSet<PathBuf>) -> Result<(), BuildError> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            collect_acaciadata_files(&path, out)?;
        } else if path.is_file() && path.extension().and_then(|e| e.to_str()) == Some("acaciadata") {
            out.insert(dunce::canonicalize(&path).unwrap_or(path));
        }
    }
    Ok(())
}

/// Write the MSBuild state files that describe `output` into `state_dir`.
fn write_state_files(state_dir: &Path, output: &SdkPrepareOutput) -> Result<(), BuildError> {
    std::fs::create_dir_all(state_dir)?;
    write_single_line(
        &state_dir.join("engine-assembly.txt"),
        &output.engine_assembly.to_string_lossy(),
    )?;
    write_optional_line(
        &state_dir.join("editor-assembly.txt"),
        output.editor_assembly.as_deref().map(Path::to_string_lossy),
    )?;
    write_optional_line(
        &state_dir.join("testing-assembly.txt"),
        output.testing_assembly.as_deref().map(Path::to_string_lossy),
    )?;
    write_optional_line(
        &state_dir.join("test-runtime.txt"),
        output.test_runtime.as_deref().map(Path::to_string_lossy),
    )?;
    write_optional_line(
        &state_dir.join("package-defines.txt"),
        (!output.package_defines.is_empty()).then_some(std::borrow::Cow::Borrowed(output.package_defines.as_str())),
    )?;
    write_optional_line(
        &state_dir.join("entry-project.txt"),
        output.entry_project.as_deref().map(Path::to_string_lossy),
    )?;
    let layouts_content = output
        .provider_layouts
        .iter()
        .map(|path| path.to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("\n");
    write_optional_line(
        &state_dir.join("provider-layouts.txt"),
        (!layouts_content.is_empty()).then_some(std::borrow::Cow::Owned(layouts_content)),
    )?;
    Ok(())
}

fn write_single_line(path: &Path, value: &str) -> Result<(), BuildError> {
    let mut bytes = value.as_bytes().to_vec();
    bytes.push(b'\n');
    write_if_different(path, &bytes)
}

/// Replaces the file at `path` unless it holds `bytes`, so its modification
/// time says when its content changed.
pub(super) fn write_if_different(path: &Path, bytes: &[u8]) -> Result<(), BuildError> {
    if std::fs::read(path).ok().as_deref() != Some(bytes) {
        acacia_paths::durable_fs::atomic_write(path, bytes)?;
    }
    Ok(())
}

fn write_optional_line(path: &Path, value: Option<std::borrow::Cow<'_, str>>) -> Result<(), BuildError> {
    match value {
        Some(text) if !text.is_empty() => write_single_line(path, &text),
        _ => {
            if path.exists() {
                std::fs::remove_file(path)?;
            }
            Ok(())
        }
    }
}
