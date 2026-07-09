use std::path::{Path, PathBuf};

use super::fs::find_csproj;
use super::managed_coreclr::build_coreclr_project;
use super::managed_field_scanner::run_field_scanner_if_assembly_exists;
use super::{BuildContext, CliError};

pub(super) fn ensure_web_has_no_package_script_exports(ctx: &BuildContext) -> Result<(), CliError> {
    for (name, dir) in &ctx.package_dirs {
        let manifest = acacia_pkg::manifest::PackageManifest::load(dir)
            .map_err(|e| CliError::Other(e.to_string()))?;
        if !manifest.exports.scripts.is_empty() {
            return Err(CliError::Other(format!(
                "web target does not support package script exports yet: package '{name}'"
            )));
        }
    }

    Ok(())
}

pub(super) fn compile_package_scripts(
    ctx: &BuildContext,
    output_dir: &Path,
    use_aot: bool,
    nativeaot_path_prepends: &[PathBuf],
    package_defines: &str,
) -> Result<(), CliError> {
    for (name, dir) in &ctx.package_dirs {
        let manifest = acacia_pkg::manifest::PackageManifest::load(dir)
            .map_err(|e| CliError::Other(e.to_string()))?;

        let patterns = &manifest.exports.scripts;
        if patterns.is_empty() {
            continue;
        }

        let scripts = acacia_pkg::csharp::collect_package_scripts(dir, patterns)
            .map_err(|e| CliError::Other(e.to_string()))?;
        if scripts.is_empty() {
            return Err(CliError::Other(format!(
                "package '{name}' declares script exports but no C# scripts matched"
            )));
        }

        let assembly_name = acacia_pkg::csharp::package_assembly_name(name);
        eprintln!(
            "  package '{name}': compiling {} scripts -> {assembly_name}.dll",
            scripts.len()
        );

        let dotnet_dir = dir.join(format!("dotnet/{assembly_name}"));
        let Some(pkg_csproj) = find_csproj(&dotnet_dir) else {
            return Err(CliError::Other(format!(
                "package '{name}' declares script exports but no .csproj was found in {}",
                dotnet_dir.display()
            )));
        };

        if use_aot {
            compile_nativeaot_package_script(
                ctx,
                output_dir,
                nativeaot_path_prepends,
                package_defines,
                &assembly_name,
                &pkg_csproj,
            )?;
        } else {
            compile_coreclr_package_script(
                ctx,
                output_dir,
                package_defines,
                &assembly_name,
                &pkg_csproj,
            )?;
        }

        eprintln!("  package '{name}': compiled {assembly_name}.dll");
    }

    Ok(())
}

fn compile_coreclr_package_script(
    ctx: &BuildContext,
    output_dir: &Path,
    package_defines: &str,
    assembly_name: &str,
    pkg_csproj: &Path,
) -> Result<(), CliError> {
    let package_output_dir = output_dir.join(assembly_name);
    build_coreclr_project(
        pkg_csproj,
        &package_output_dir,
        "Debug",
        &ctx.cache_dir
            .join("field-scanner/packages")
            .join(assembly_name),
        package_defines,
    )
}

fn compile_nativeaot_package_script(
    ctx: &BuildContext,
    output_dir: &Path,
    nativeaot_path_prepends: &[PathBuf],
    package_defines: &str,
    assembly_name: &str,
    pkg_csproj: &Path,
) -> Result<(), CliError> {
    let builder = acacia_scripting_build::NativeAotBuilder::new(pkg_csproj)
        .output_dir(output_dir)
        .configuration("Release")
        .runtime_identifier(ctx.target.dotnet_rid())
        .msbuild_property("AcaciaEnginePackageDefines", package_defines.to_string())
        .prepend_path(nativeaot_path_prepends.to_vec());
    builder.build()?;
    run_field_scanner_if_assembly_exists(
        pkg_csproj,
        output_dir,
        &ctx.cache_dir
            .join("field-scanner/packages")
            .join(assembly_name),
    )
}
