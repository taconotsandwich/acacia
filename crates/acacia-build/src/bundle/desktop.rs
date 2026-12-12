use std::io::{Error, ErrorKind};
use std::path::{Path, PathBuf};

use acacia_fs::copy_dir_if_exists;
use acacia_project::bundle_staging::{
    StagedDestinations, declared_source_metadata, declared_source_path, reserve_destination, reserve_tree,
    stage_native_libraries, stage_resources,
};
use acacia_project::manifest::{BundleSection, ProjectManifest};
use acacia_project::native_build::bundle_with_native_build_outputs;

use super::{executable_parent_payload, replace_bundle_dir};
use crate::platform::ManagedHostMode;

mod linux;
mod macos;
mod windows;
#[cfg(test)]
use macos::is_macho_magic;
use macos::{build_info_plist, sign_macos_bundle};

struct ProjectBundleDeclarations {
    project_dir: PathBuf,
    manifest: ProjectManifest,
}

/// Bundle a game build into a macOS .app bundle, signed with
/// `codesign_identity`; `None` or a blank identity signs with the first
/// keychain identity, or ad hoc when there is none.
pub fn bundle_macos(
    output_dir: &Path,
    app_name: &str,
    executable: &Path,
    managed_host_mode: Option<ManagedHostMode>,
    codesign_identity: Option<&str>,
    deadline: Option<std::time::Instant>,
    canceled: &(dyn Fn() -> bool + Send + Sync),
) -> Result<(), crate::BuildError> {
    acacia_process_supervisor::check_cancellation("bundle macOS application", deadline, canceled)?;
    let declarations = load_project_bundle_declarations(executable)?;
    let project_dir = declarations.project_dir.as_path();
    let profile = build_profile_for_executable(project_dir, executable);
    let bundle = bundle_with_native_build_outputs(
        &declarations.manifest.bundle,
        &declarations.manifest.build.native,
        "macos",
        profile,
    );
    let declared_entitlements = declared_entitlements(project_dir, &bundle)?;
    let merged_entitlements = (managed_host_mode == Some(ManagedHostMode::CoreClr))
        .then(|| macos::merge_coreclr_entitlements(declared_entitlements.as_deref()))
        .transpose()?;
    let entitlements = merged_entitlements
        .as_ref()
        .map(tempfile::NamedTempFile::path)
        .or(declared_entitlements.as_deref());
    let bundle_name = format!("{}.app", app_name);

    replace_bundle_dir(output_dir, &bundle_name, |app_dir| {
        let contents = app_dir.join("Contents");
        let macos_dir = contents.join("MacOS");
        let resources = contents.join("Resources");
        let executable_destination = macos_dir.join(app_name);

        std::fs::create_dir_all(&macos_dir)?;
        std::fs::create_dir_all(&resources)?;

        std::fs::copy(executable, &executable_destination)?;
        let mut destinations = StagedDestinations::new("macos");
        reserve_destination(&mut destinations, &executable_destination, "bundle executable")?;
        copy_dir_if_exists(
            &executable_parent_payload(executable).join("data"),
            &resources.join("data"),
        )?;
        copy_dir_if_exists(
            &executable_parent_payload(executable).join("scripts"),
            &resources.join("scripts"),
        )?;
        reserve_tree(&mut destinations, &resources.join("data"), "generated runtime data")?;
        reserve_tree(
            &mut destinations,
            &resources.join("scripts"),
            "generated managed scripts",
        )?;
        stage_native_libraries(
            project_dir,
            &bundle,
            "macos",
            &contents.join("Frameworks"),
            &mut destinations,
        )?;
        stage_resources(project_dir, &bundle, "macos", &resources, &mut destinations)?;

        let plist = build_info_plist(app_name, &bundle.macos.info_plist)?;
        std::fs::write(contents.join("Info.plist"), plist)?;
        sign_macos_bundle(
            app_dir,
            &executable_destination,
            entitlements,
            codesign_identity,
            deadline,
            canceled,
        )?;
        acacia_process_supervisor::check_cancellation("publish macOS application", deadline, canceled)?;

        Ok(())
    })
}

/// Bundle a game build for Windows.
pub fn bundle_windows(
    output_dir: &Path,
    app_name: &str,
    executable: &Path,
    deadline: Option<std::time::Instant>,
    canceled: &(dyn Fn() -> bool + Send + Sync),
) -> Result<(), crate::BuildError> {
    acacia_process_supervisor::check_cancellation("bundle Windows application", deadline, canceled)?;
    let declarations = load_project_bundle_declarations(executable)?;
    let project_dir = declarations.project_dir.as_path();
    let profile = build_profile_for_executable(project_dir, executable);
    let bundle = bundle_with_native_build_outputs(
        &declarations.manifest.bundle,
        &declarations.manifest.build.native,
        "windows",
        profile,
    );

    replace_bundle_dir(output_dir, app_name, |bundle_dir| {
        let executable_destination = bundle_dir.join(format!("{}.exe", app_name));
        std::fs::copy(executable, &executable_destination)?;
        let mut destinations = StagedDestinations::new("windows");
        reserve_destination(&mut destinations, &executable_destination, "bundle executable")?;
        copy_dir_if_exists(
            &executable_parent_payload(executable).join("data"),
            &bundle_dir.join("data"),
        )?;
        copy_dir_if_exists(
            &executable_parent_payload(executable).join("scripts"),
            &bundle_dir.join("scripts"),
        )?;
        reserve_tree(&mut destinations, &bundle_dir.join("data"), "generated runtime data")?;
        reserve_tree(
            &mut destinations,
            &bundle_dir.join("scripts"),
            "generated managed scripts",
        )?;
        stage_native_libraries(project_dir, &bundle, "windows", bundle_dir, &mut destinations)?;
        stage_resources(project_dir, &bundle, "windows", bundle_dir, &mut destinations)?;
        windows::stage_mingw_runtime(bundle_dir, deadline, canceled)?;
        acacia_process_supervisor::check_cancellation("publish Windows application", deadline, canceled)?;
        Ok(())
    })
}

/// Bundle a game build for Linux.
pub fn bundle_linux(
    output_dir: &Path,
    app_name: &str,
    executable: &Path,
    strip_annotations_target: Option<&str>,
) -> Result<(), std::io::Error> {
    let declarations = load_project_bundle_declarations(executable)?;
    let project_dir = declarations.project_dir.as_path();
    let platform = linux_platform_token(project_dir, executable);
    let profile = build_profile_for_executable(project_dir, executable);
    let bundle = bundle_with_native_build_outputs(
        &declarations.manifest.bundle,
        &declarations.manifest.build.native,
        platform,
        profile,
    );

    replace_bundle_dir(output_dir, app_name, |bundle_dir| {
        let executable_destination = bundle_dir.join(app_name);
        let script_path = bundle_dir.join("launch.sh");
        std::fs::copy(executable, &executable_destination)?;
        if let Some(target) = strip_annotations_target {
            linux::strip_annotations(&executable_destination, target)?;
        }
        let mut destinations = StagedDestinations::new(platform);
        reserve_destination(&mut destinations, &executable_destination, "bundle executable")?;
        reserve_destination(&mut destinations, &script_path, "generated Linux launch script")?;
        copy_dir_if_exists(
            &executable_parent_payload(executable).join("data"),
            &bundle_dir.join("data"),
        )?;
        copy_dir_if_exists(
            &executable_parent_payload(executable).join("scripts"),
            &bundle_dir.join("scripts"),
        )?;
        reserve_tree(&mut destinations, &bundle_dir.join("data"), "generated runtime data")?;
        reserve_tree(
            &mut destinations,
            &bundle_dir.join("scripts"),
            "generated managed scripts",
        )?;
        stage_native_libraries(project_dir, &bundle, platform, bundle_dir, &mut destinations)?;
        stage_resources(project_dir, &bundle, platform, bundle_dir, &mut destinations)?;

        let executable_name = app_name.replace('\'', "'\\''");
        let script = format!("#!/bin/sh\ncd -- \"$(dirname -- \"$0\")\" || exit\nexec './{executable_name}' \"$@\"\n");
        std::fs::write(&script_path, script)?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&script_path, std::fs::Permissions::from_mode(0o755))?;
            let exe_path = bundle_dir.join(app_name);
            std::fs::set_permissions(&exe_path, std::fs::Permissions::from_mode(0o755))?;
        }

        Ok(())
    })
}

fn load_project_bundle_declarations(executable: &Path) -> Result<ProjectBundleDeclarations, std::io::Error> {
    let search_root = executable.parent().unwrap_or(executable);
    for project_dir in search_root.ancestors() {
        let manifest_path = project_dir.join("acacia.toml");
        if !manifest_path.is_file() {
            continue;
        }
        let manifest = ProjectManifest::load(project_dir).map_err(|error| {
            Error::new(
                ErrorKind::InvalidData,
                format!(
                    "failed to load bundle declarations from {}: {error}",
                    manifest_path.display()
                ),
            )
        })?;
        return Ok(ProjectBundleDeclarations {
            project_dir: project_dir.to_path_buf(),
            manifest,
        });
    }
    Ok(ProjectBundleDeclarations {
        project_dir: PathBuf::new(),
        manifest: ProjectManifest::default(),
    })
}

fn linux_platform_token(project_dir: &Path, executable: &Path) -> &'static str {
    let build_dir = project_dir.join("builds");
    let target_dir = executable
        .strip_prefix(build_dir)
        .ok()
        .and_then(|relative| relative.components().next())
        .and_then(|component| component.as_os_str().to_str());
    match target_dir {
        Some("steamos") => "steamos",
        Some("fedora") => "fedora",
        Some("ubuntu") => "ubuntu",
        _ => "linux",
    }
}

fn build_profile_for_executable(project_dir: &Path, executable: &Path) -> &'static str {
    let build_dir = project_dir.join("builds");
    let Ok(relative) = executable.strip_prefix(build_dir) else {
        return "dev";
    };
    let mut components = relative
        .components()
        .filter_map(|component| component.as_os_str().to_str());
    let first = components.next();
    let profile_component = if first == Some("tests") {
        // builds/tests/<target>/<debug|release>/linked/<exe>
        let _target = components.next();
        components.next()
    } else {
        // builds/<target>/<dev|release>/[server/]linked/<exe>
        components.next()
    };
    match profile_component {
        Some("release") => "release",
        _ => "dev",
    }
}

fn declared_entitlements(project_dir: &Path, bundle: &BundleSection) -> Result<Option<PathBuf>, std::io::Error> {
    let Some(source) = bundle.macos.entitlements.as_deref() else {
        return Ok(None);
    };
    let path = declared_source_path(project_dir, "macOS entitlements", source)?;
    let metadata = declared_source_metadata("macOS entitlements", source, &path)?;
    if !metadata.is_file() {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            format!("bundle macOS entitlements source '{source}' is not a file"),
        ));
    }
    Ok(Some(path))
}

#[cfg(test)]
#[path = "../tests/bundle/desktop/mod.rs"]
mod tests;
