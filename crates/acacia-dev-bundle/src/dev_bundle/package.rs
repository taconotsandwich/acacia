use std::{
    io::Read,
    path::{Path, PathBuf},
};

use acacia_dev_support::require_tool_in_path;
use acacia_paths::install::Bundle;

use crate::target_platform::{BundleTargetPlatform, TargetPlatform};

use super::{
    BundleError,
    file_ops::{copy_dir_contents, remove_dir_if_exists, write_text_file},
    native_libs::finish_native_libs,
    process::run_status,
    stage::{BUNDLE_SHORT_VERSION, macos_editor_helper_app_path},
};

/// How the macOS `.app` is signed and (optionally) notarized before it is
/// wrapped in a DMG.
///
/// The signing identity is a plain codesign identity string. When the caller
/// supplies none, packaging falls back to the ad-hoc identity `-`: a real,
/// fully exercised signing path (hardened runtime, entitlements, sealed
/// resources) that needs no Developer ID and no keychain, so the whole pipeline
/// is testable and locally runnable. A Developer ID is the same path with a
/// different identity string, not a separate code path.
#[derive(Debug)]
pub(crate) struct MacosPackageOptions<'a> {
    /// The codesign identity, e.g. `Developer ID Application: …`, or `-` for
    /// ad-hoc.
    pub(crate) signing_identity: &'a str,
    /// A `notarytool` keychain profile name. When present, the finished DMG is
    /// submitted for notarization and stapled; when absent, notarization is
    /// skipped with a message.
    pub(crate) notarize_profile: Option<&'a str>,
}

impl<'a> MacosPackageOptions<'a> {
    /// An install signs with the flag's identity, then the environment's, then
    /// ad hoc. Falling back to ad hoc returns a warning, since an app signed ad
    /// hoc loses its TCC grants on every reinstall; an explicit `-` does not.
    pub(crate) fn for_install(
        signing_identity: Option<&'a str>,
        overrides: &'a acacia_build::EnvOverrides,
    ) -> (Self, Option<String>) {
        let chosen = chosen_identity(signing_identity, overrides);
        let warning = chosen.is_none().then(|| {
            format!(
                "no signing identity, so the app is signed ad hoc and macOS forgets its permissions on every \
                 reinstall: pass --signing-identity <identity> or set {}; --signing-identity - signs ad hoc \
                 without this warning",
                acacia_build::EnvOverrides::CODESIGN_IDENTITY
            )
        });
        let options = Self {
            signing_identity: chosen.unwrap_or("-"),
            notarize_profile: None,
        };
        (options, warning)
    }

    pub(super) fn for_package(
        signing_identity: Option<&'a str>,
        notarize_profile: Option<&'a str>,
        overrides: &'a acacia_build::EnvOverrides,
    ) -> Result<Self, BundleError> {
        let options = Self {
            signing_identity: chosen_identity(signing_identity, overrides).unwrap_or("-"),
            notarize_profile: notarize_profile.or_else(|| nonblank(overrides.notarize_profile.as_deref())),
        };
        if options.notarize_profile.is_some() && options.is_ad_hoc() {
            return Err(BundleError::NotarizeRequiresNonAdHocIdentity);
        }
        Ok(options)
    }

    fn is_ad_hoc(&self) -> bool {
        self.signing_identity == "-"
    }
}

fn chosen_identity<'a>(flag: Option<&'a str>, overrides: &'a acacia_build::EnvOverrides) -> Option<&'a str> {
    flag.or_else(|| nonblank(overrides.codesign_identity.as_deref()))
}

fn nonblank(value: Option<&str>) -> Option<&str> {
    value.filter(|value| !value.trim().is_empty())
}

/// Where packaging writes, under the engine output root `output`.
fn package_root(output: &Path) -> PathBuf {
    output.join("dev-package")
}

/// The folder the DMG is made from, holding the signed app; `.noindex`
/// keeps Spotlight from offering that copy as an app to launch.
pub(super) fn dmg_source_dir(output: &Path) -> PathBuf {
    package_root(output).join("macos.noindex")
}

/// Package a staged macOS `.app` into a signed, DMG-wrapped, distributable
/// artifact.
///
/// Staging materializes the `.app`'s binaries as symlinks into cargo output for
/// speed, but signing and DMG packaging require real files: a symlinked
/// executable cannot carry its own signature and hdiutil would archive the
/// link, not the binary. So the packaging step deep-copies the staged tree into
/// the shippable artifact first (`copy_dir_contents` reads through the
/// symlinks), then deep-signs it inside-out and wraps it in the DMG. Returns the
/// DMG path.
pub(super) fn package_macos_app(
    output: &Path,
    app_dir: &Path,
    options: &MacosPackageOptions,
) -> Result<PathBuf, BundleError> {
    require_tool_in_path("codesign")?;
    require_tool_in_path("hdiutil")?;
    if !app_dir.is_dir() {
        return Err(BundleError::MissingStagedBundle {
            kind: "staged .app",
            path: app_dir.to_path_buf(),
        });
    }
    let app_name = app_dir.file_name().ok_or_else(|| BundleError::MissingAppName {
        path: app_dir.to_path_buf(),
    })?;

    // Deep-copy the staged tree into a DMG staging root, resolving the staging
    // symlinks into real files.
    let dmg_root = dmg_source_dir(output);
    remove_dir_if_exists(&dmg_root)?;
    let signed_app = dmg_root.join(app_name);
    copy_dir_contents(app_dir, &signed_app)?;
    finish_native_libs(output, &Bundle::macos(signed_app.join("Contents")))?;

    sign_macos_app(output, &signed_app, options)?;

    // A drag-to-install `/Applications` affordance, the standard DMG layout.
    symlink_applications(&dmg_root.join("Applications"))?;

    let dmg = package_root(output).join(format!("acacia-{BUNDLE_SHORT_VERSION}-macos.dmg"));
    if dmg.exists() {
        std::fs::remove_file(&dmg).map_err(|source| BundleError::IO {
            action: "remove",
            path: dmg.clone(),
            source,
        })?;
    }
    run_status(
        output,
        "hdiutil",
        &[
            "create".to_string(),
            "-volname".to_string(),
            format!("Acacia {BUNDLE_SHORT_VERSION}"),
            "-srcfolder".to_string(),
            dmg_root.display().to_string(),
            "-ov".to_string(),
            "-format".to_string(),
            "UDZO".to_string(),
            dmg.display().to_string(),
        ],
    )?;
    // Sign the DMG itself so Gatekeeper trusts the container, not just its
    // payload. A DMG is not code, so it takes neither runtime nor entitlements.
    codesign(output, options, None, &dmg)?;
    run_status(
        output,
        "codesign",
        &[
            "--verify".to_string(),
            "--strict".to_string(),
            dmg.display().to_string(),
        ],
    )?;
    run_status(output, "hdiutil", &["verify".to_string(), dmg.display().to_string()])?;

    notarize(output, options, &dmg)?;

    println!("signed app: {}", signed_app.display());
    Ok(dmg)
}

/// Sign a throwaway file with the identity and timestamp flags the app will
/// be signed with, before anything is built: a missing, ambiguous or locked
/// identity, or an unreachable timestamp server, fails in seconds instead of
/// after the build.
pub(crate) fn check_signing_identity(output: &Path, options: &MacosPackageOptions) -> Result<(), BundleError> {
    require_tool_in_path("codesign")?;
    let probe = package_root(output).join("signing-check");
    write_text_file(&probe, "acacia signing check\n")?;
    let signed = codesign(output, options, None, &probe);
    std::fs::remove_file(&probe).map_err(|source| BundleError::IO {
        action: "remove",
        path: probe,
        source,
    })?;
    signed.map_err(|source| BundleError::SigningIdentityFailed {
        identity: options.signing_identity.to_owned(),
        source: Box::new(source),
    })
}

pub(crate) fn sign_macos_app(output: &Path, app: &Path, options: &MacosPackageOptions) -> Result<(), BundleError> {
    require_tool_in_path("codesign")?;
    // Sign inside-out: every Mach-O first, then the nested editor helper, then
    // the outer bundle, so each container seals already-valid nested code.
    let entitlements = package_root(output).join("engine.entitlements");
    write_text_file(
        &entitlements,
        &acacia_scripting_build::macos::coreclr_hardened_runtime_entitlements_xml(),
    )?;
    let mut machos = Vec::new();
    collect_macho_files(app, &mut machos)?;
    // Deepest paths first keeps any nested code signed before its container.
    machos.sort_by_key(|path| std::cmp::Reverse(path.components().count()));
    for macho in &machos {
        codesign(output, options, Some(&entitlements), macho)?;
    }
    let editor_helper_app = macos_editor_helper_app_path(app);
    if !editor_helper_app.is_dir() {
        return Err(BundleError::MissingStagedBundle {
            kind: "nested editor helper app",
            path: editor_helper_app,
        });
    }
    codesign(output, options, Some(&entitlements), &editor_helper_app)?;
    codesign(output, options, Some(&entitlements), app)?;
    run_status(
        output,
        "codesign",
        &[
            "--verify".to_string(),
            "--deep".to_string(),
            "--strict".to_string(),
            app.display().to_string(),
        ],
    )?;

    Ok(())
}

/// Package a staged directory-tree bundle (Linux headed/CLI, or a headless CLI
/// bundle on any host) into a distributable `.tar.gz`.
///
/// Linux staging also uses symlinks, so — as on macOS — the tree is deep-copied
/// under a single top-level versioned directory (`acacia-<version>/`) first,
/// which resolves the symlinks into real files with their executable bits, and
/// the archive is built from that real-file copy. Returns the tarball path.
pub(super) fn package_tarball(
    output: &Path,
    bundle_dir: &Path,
    target: TargetPlatform,
) -> Result<PathBuf, BundleError> {
    require_tool_in_path("tar")?;
    if !bundle_dir.is_dir() {
        return Err(BundleError::MissingStagedBundle {
            kind: "staged bundle",
            path: bundle_dir.to_path_buf(),
        });
    }
    let top_level = format!("acacia-{BUNDLE_SHORT_VERSION}");
    let staging = package_root(output).join("tar");
    remove_dir_if_exists(&staging)?;
    copy_dir_contents(bundle_dir, &staging.join(&top_level))?;
    finish_native_libs(output, &Bundle::prefix(staging.join(&top_level)))?;

    let tarball = package_root(output).join(format!("acacia-{BUNDLE_SHORT_VERSION}-{}.tar.gz", target.id()));
    if tarball.exists() {
        std::fs::remove_file(&tarball).map_err(|source| BundleError::IO {
            action: "remove",
            path: tarball.clone(),
            source,
        })?;
    }
    run_status(
        output,
        "tar",
        &[
            "-czf".to_string(),
            tarball.display().to_string(),
            "-C".to_string(),
            staging.display().to_string(),
            top_level,
        ],
    )?;
    Ok(tarball)
}

fn codesign(
    output: &Path,
    options: &MacosPackageOptions,
    entitlements: Option<&Path>,
    target: &Path,
) -> Result<(), BundleError> {
    let mut args = vec![
        "--force".to_string(),
        "--sign".to_string(),
        options.signing_identity.to_string(),
    ];
    if let Some(entitlements) = entitlements {
        // Hardened runtime (required for notarization) plus the entitlements the
        // hosted engine needs to run under it.
        args.push("--options".to_string());
        args.push("runtime".to_string());
        args.push("--entitlements".to_string());
        args.push(entitlements.display().to_string());
    }
    // A secure timestamp is required for notarization but needs a real identity
    // and Apple's timestamp server; the ad-hoc path skips it so it stays offline.
    if options.is_ad_hoc() {
        args.push("--timestamp=none".to_string());
    } else {
        args.push("--timestamp".to_string());
    }
    args.push(target.display().to_string());
    run_status(output, "codesign", &args)
}

fn notarize(output: &Path, options: &MacosPackageOptions, dmg: &Path) -> Result<(), BundleError> {
    let Some(profile) = options.notarize_profile else {
        println!("notarization: skipped (pass --notarize-profile or set ACACIA_NOTARIZE_PROFILE to enable)");
        return Ok(());
    };
    require_tool_in_path("xcrun")?;
    run_status(
        output,
        "xcrun",
        &[
            "notarytool".to_string(),
            "submit".to_string(),
            dmg.display().to_string(),
            "--keychain-profile".to_string(),
            profile.to_string(),
            "--wait".to_string(),
        ],
    )?;
    run_status(
        output,
        "xcrun",
        &["stapler".to_string(), "staple".to_string(), dmg.display().to_string()],
    )?;
    run_status(
        output,
        "xcrun",
        &["stapler".to_string(), "validate".to_string(), dmg.display().to_string()],
    )?;
    println!("notarized: {}", dmg.display());
    Ok(())
}

/// Recursively collect every regular file under `dir` whose leading bytes mark
/// it as a Mach-O image (thin or universal). These are the nested binaries
/// codesign must sign before the bundle is sealed; everything else (managed
/// `.dll`s, `.json`, plists, templates) is sealed as an inert resource.
fn collect_macho_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), BundleError> {
    for entry in std::fs::read_dir(dir).map_err(|source| BundleError::IO {
        action: "read",
        path: dir.to_path_buf(),
        source,
    })? {
        let entry = entry.map_err(|source| BundleError::IO {
            action: "read entry in",
            path: dir.to_path_buf(),
            source,
        })?;
        let path = entry.path();
        let file_type = entry.file_type().map_err(|source| BundleError::IO {
            action: "stat",
            path: path.clone(),
            source,
        })?;
        if file_type.is_dir() {
            collect_macho_files(&path, out)?;
        } else if file_type.is_file() && is_macho(&path)? {
            out.push(path);
        }
    }
    Ok(())
}

fn is_macho(path: &Path) -> Result<bool, BundleError> {
    let mut file = std::fs::File::open(path).map_err(|source| BundleError::IO {
        action: "open",
        path: path.to_path_buf(),
        source,
    })?;
    let mut magic = [0u8; 4];
    match file.read_exact(&mut magic) {
        Ok(()) => Ok(is_macho_magic(magic)),
        // A file shorter than four bytes cannot be a Mach-O image.
        Err(err) if err.kind() == std::io::ErrorKind::UnexpectedEof => Ok(false),
        Err(source) => Err(BundleError::IO {
            action: "read",
            path: path.to_path_buf(),
            source,
        }),
    }
}

fn is_macho_magic(magic: [u8; 4]) -> bool {
    matches!(
        magic,
        // MH_MAGIC / MH_CIGAM (32-bit, both byte orders).
        [0xFE, 0xED, 0xFA, 0xCE] | [0xCE, 0xFA, 0xED, 0xFE]
        // MH_MAGIC_64 / MH_CIGAM_64 (64-bit, both byte orders).
        | [0xFE, 0xED, 0xFA, 0xCF] | [0xCF, 0xFA, 0xED, 0xFE]
        // FAT_MAGIC / FAT_CIGAM (universal, both byte orders).
        | [0xCA, 0xFE, 0xBA, 0xBE] | [0xBE, 0xBA, 0xFE, 0xCA]
        // FAT_MAGIC_64 / FAT_CIGAM_64 (64-bit universal headers).
        | [0xCA, 0xFE, 0xBA, 0xBF] | [0xBF, 0xBA, 0xFE, 0xCA]
    )
}

#[cfg(unix)]
fn symlink_applications(link: &Path) -> Result<(), BundleError> {
    if link.exists() || link.is_symlink() {
        std::fs::remove_file(link).map_err(|source| BundleError::IO {
            action: "remove",
            path: link.to_path_buf(),
            source,
        })?;
    }
    std::os::unix::fs::symlink("/Applications", link).map_err(|source| BundleError::SymlinkPath {
        link: link.to_path_buf(),
        target: PathBuf::from("/Applications"),
        source,
    })
}

#[cfg(not(unix))]
fn symlink_applications(_link: &Path) -> Result<(), BundleError> {
    Ok(())
}

#[cfg(test)]
#[path = "../tests/dev_bundle/package/mod.rs"]
mod tests;
