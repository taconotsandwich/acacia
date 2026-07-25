use std::{
    io::Read,
    path::{Path, PathBuf},
};

use super::{
    file_ops::{copy_dir_contents, remove_dir_if_exists, write_text_file},
    options::DesktopTargetPlatform,
    process::{require_tool_in_path, run_status},
    stage::BUNDLE_SHORT_VERSION,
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
pub(super) struct MacosPackageOptions<'a> {
    /// The codesign identity, e.g. `Developer ID Application: …`, or `-` for
    /// ad-hoc.
    pub(super) signing_identity: &'a str,
    /// A `notarytool` keychain profile name. When present, the finished DMG is
    /// submitted for notarization and stapled; when absent, notarization is
    /// skipped with a message.
    pub(super) notarize_profile: Option<&'a str>,
}

impl MacosPackageOptions<'_> {
    fn is_ad_hoc(&self) -> bool {
        self.signing_identity == "-"
    }
}

/// The `.NET` runtime the engine hosts uses a JIT and loads managed assemblies
/// (and native runtime dylibs) that are not individually Developer-ID signed.
/// Under the hardened runtime — which notarization requires — a process cannot
/// do either without these entitlements, so a signed engine would crash on
/// launch without them. They are the minimal set required for the engine to run
/// when signed, applied to every hosted executable.
const ENGINE_ENTITLEMENTS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>com.apple.security.cs.allow-jit</key>
	<true/>
	<key>com.apple.security.cs.allow-unsigned-executable-memory</key>
	<true/>
	<key>com.apple.security.cs.disable-library-validation</key>
	<true/>
</dict>
</plist>
"#;

fn package_root(root: &Path) -> PathBuf {
    root.join("target/dev-package")
}

/// Package a staged macOS `.app` into a signed, DMG-wrapped, distributable
/// artifact.
///
/// Staging materializes the `.app`'s binaries as symlinks into `target/` for
/// speed, but signing and DMG packaging require real files: a symlinked
/// executable cannot carry its own signature and hdiutil would archive the
/// link, not the binary. So the packaging step deep-copies the staged tree into
/// the shippable artifact first (`copy_dir_contents` reads through the
/// symlinks), then deep-signs it inside-out and wraps it in the DMG. Returns the
/// DMG path.
pub(super) fn package_macos_app(
    root: &Path,
    app_dir: &Path,
    options: &MacosPackageOptions,
) -> Result<PathBuf, String> {
    require_tool_in_path("codesign")?;
    require_tool_in_path("hdiutil")?;
    if !app_dir.is_dir() {
        return Err(format!("missing staged .app: {}", app_dir.display()));
    }
    let app_name = app_dir
        .file_name()
        .ok_or_else(|| format!("missing .app name: {}", app_dir.display()))?;

    // Deep-copy the staged tree into a DMG staging root, resolving the staging
    // symlinks into real files.
    let dmg_root = package_root(root).join("macos");
    remove_dir_if_exists(&dmg_root)?;
    let signed_app = dmg_root.join(app_name);
    copy_dir_contents(app_dir, &signed_app)?;

    // Sign inside-out: every nested Mach-O first, then the bundle itself, so the
    // bundle seal covers already-valid nested code.
    let entitlements = package_root(root).join("engine.entitlements");
    write_text_file(&entitlements, ENGINE_ENTITLEMENTS)?;
    let mut machos = Vec::new();
    collect_macho_files(&signed_app, &mut machos)?;
    // Deepest paths first keeps any nested code signed before its container.
    machos.sort_by_key(|path| std::cmp::Reverse(path.components().count()));
    for macho in &machos {
        codesign(root, options, Some(&entitlements), macho)?;
    }
    codesign(root, options, Some(&entitlements), &signed_app)?;
    run_status(
        root,
        "codesign",
        &[
            "--verify".to_string(),
            "--deep".to_string(),
            "--strict".to_string(),
            signed_app.display().to_string(),
        ],
    )?;

    // A drag-to-install `/Applications` affordance, the standard DMG layout.
    symlink_applications(&dmg_root.join("Applications"))?;

    let dmg = package_root(root).join(format!("acacia-{BUNDLE_SHORT_VERSION}-macos.dmg"));
    if dmg.exists() {
        std::fs::remove_file(&dmg).map_err(|err| format!("remove {}: {err}", dmg.display()))?;
    }
    run_status(
        root,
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
    codesign(root, options, None, &dmg)?;
    run_status(
        root,
        "codesign",
        &[
            "--verify".to_string(),
            "--strict".to_string(),
            dmg.display().to_string(),
        ],
    )?;
    run_status(
        root,
        "hdiutil",
        &["verify".to_string(), dmg.display().to_string()],
    )?;

    notarize(root, options, &dmg)?;

    println!("signed app: {}", signed_app.display());
    Ok(dmg)
}

/// Package a staged directory-tree bundle (Linux headed/CLI, or a headless CLI
/// bundle on any host) into a distributable `.tar.gz`.
///
/// Linux staging also uses symlinks, so — as on macOS — the tree is deep-copied
/// under a single top-level versioned directory (`acacia-<version>/`) first,
/// which resolves the symlinks into real files with their executable bits, and
/// the archive is built from that real-file copy. Returns the tarball path.
pub(super) fn package_tarball(
    root: &Path,
    bundle_dir: &Path,
    target: DesktopTargetPlatform,
) -> Result<PathBuf, String> {
    require_tool_in_path("tar")?;
    if !bundle_dir.is_dir() {
        return Err(format!("missing staged bundle: {}", bundle_dir.display()));
    }
    let top_level = format!("acacia-{BUNDLE_SHORT_VERSION}");
    let staging = package_root(root).join("tar");
    remove_dir_if_exists(&staging)?;
    copy_dir_contents(bundle_dir, &staging.join(&top_level))?;

    let tarball = package_root(root).join(format!(
        "acacia-{BUNDLE_SHORT_VERSION}-{}.tar.gz",
        target.id()
    ));
    if tarball.exists() {
        std::fs::remove_file(&tarball)
            .map_err(|err| format!("remove {}: {err}", tarball.display()))?;
    }
    run_status(
        root,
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
    root: &Path,
    options: &MacosPackageOptions,
    entitlements: Option<&Path>,
    target: &Path,
) -> Result<(), String> {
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
    run_status(root, "codesign", &args)
}

fn notarize(root: &Path, options: &MacosPackageOptions, dmg: &Path) -> Result<(), String> {
    let Some(profile) = options.notarize_profile else {
        println!("notarization: skipped (pass --notarize-profile <keychain-profile> to enable)");
        return Ok(());
    };
    require_tool_in_path("xcrun")?;
    run_status(
        root,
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
        root,
        "xcrun",
        &[
            "stapler".to_string(),
            "staple".to_string(),
            dmg.display().to_string(),
        ],
    )?;
    run_status(
        root,
        "xcrun",
        &[
            "stapler".to_string(),
            "validate".to_string(),
            dmg.display().to_string(),
        ],
    )?;
    println!("notarized: {}", dmg.display());
    Ok(())
}

/// Recursively collect every regular file under `dir` whose leading bytes mark
/// it as a Mach-O image (thin or universal). These are the nested binaries
/// codesign must sign before the bundle is sealed; everything else (managed
/// `.dll`s, `.json`, plists, templates) is sealed as an inert resource.
fn collect_macho_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    for entry in std::fs::read_dir(dir).map_err(|err| format!("read {}: {err}", dir.display()))? {
        let entry = entry.map_err(|err| format!("read {} entry: {err}", dir.display()))?;
        let path = entry.path();
        let file_type = entry
            .file_type()
            .map_err(|err| format!("stat {}: {err}", path.display()))?;
        if file_type.is_dir() {
            collect_macho_files(&path, out)?;
        } else if file_type.is_file() && is_macho(&path)? {
            out.push(path);
        }
    }
    Ok(())
}

fn is_macho(path: &Path) -> Result<bool, String> {
    let mut file =
        std::fs::File::open(path).map_err(|err| format!("open {}: {err}", path.display()))?;
    let mut magic = [0u8; 4];
    match file.read_exact(&mut magic) {
        Ok(()) => Ok(is_macho_magic(magic)),
        // A file shorter than four bytes cannot be a Mach-O image.
        Err(err) if err.kind() == std::io::ErrorKind::UnexpectedEof => Ok(false),
        Err(err) => Err(format!("read {}: {err}", path.display())),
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
fn symlink_applications(link: &Path) -> Result<(), String> {
    if link.exists() || link.is_symlink() {
        std::fs::remove_file(link).map_err(|err| format!("remove {}: {err}", link.display()))?;
    }
    std::os::unix::fs::symlink("/Applications", link)
        .map_err(|err| format!("symlink {}: {err}", link.display()))
}

#[cfg(not(unix))]
fn symlink_applications(_link: &Path) -> Result<(), String> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_macho_and_universal_magics_but_not_managed_or_text() {
        // Thin arm64 image (MH_MAGIC_64, little-endian on disk) and a universal
        // binary (FAT_MAGIC) are Mach-O.
        assert!(is_macho_magic([0xCF, 0xFA, 0xED, 0xFE]));
        assert!(is_macho_magic([0xCA, 0xFE, 0xBA, 0xBE]));
        assert!(is_macho_magic([0xCA, 0xFE, 0xBA, 0xBF]));
        // A managed PE assembly (`MZ…`) and plain text are not.
        assert!(!is_macho_magic([b'M', b'Z', 0x90, 0x00]));
        assert!(!is_macho_magic([b'{', b'\n', b' ', b' ']));
    }

    #[test]
    fn is_macho_reports_false_for_short_and_text_files() {
        let temp = tempfile::tempdir().unwrap();
        let short = temp.path().join("short");
        std::fs::write(&short, b"MZ").unwrap();
        assert!(!is_macho(&short).unwrap());
        let text = temp.path().join("text.json");
        std::fs::write(&text, b"{ \"mode\": \"custom\" }").unwrap();
        assert!(!is_macho(&text).unwrap());
    }

    /// Compile a real, minimal Mach-O so codesign has genuine images to sign:
    /// it rejects fabricated byte blobs.
    #[cfg(target_os = "macos")]
    fn compile_macho(dir: &Path, name: &str) -> PathBuf {
        use std::process::Command;

        let source = dir.join(format!("{name}.c"));
        std::fs::write(&source, b"int main(void) { return 0; }\n").unwrap();
        let binary = dir.join(name);
        let status = Command::new("cc")
            .arg(&source)
            .arg("-o")
            .arg(&binary)
            .status()
            .expect("run cc");
        assert!(status.success(), "cc failed to build {name}");
        binary
    }

    /// Stage a full macOS `.app` with the existing helpers (which materialize
    /// binaries as symlinks), then package it ad-hoc. Proves the packaging step:
    ///   - deep-copies the staged tree into real files (no symlinks survive), so
    ///     the shippable `.app` is signable and archivable;
    ///   - deep-signs it such that `codesign --verify --deep --strict` passes;
    ///   - produces a signed DMG that both `codesign` and `hdiutil` verify.
    #[cfg(target_os = "macos")]
    #[test]
    fn ad_hoc_packaging_deep_signs_real_files_and_builds_a_verifiable_dmg() {
        use std::process::Command;

        use super::super::stage::{stage_macos_acacia_bundle, AcaciaBundleStage};

        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let bin_dir = root.join("target/release");
        std::fs::create_dir_all(&bin_dir).unwrap();
        let launcher_bin = compile_macho(&bin_dir, "acacia-launcher");
        let editor_bin = compile_macho(&bin_dir, "acacia-editor-shell");
        let cli_bin = compile_macho(&bin_dir, "acacia");
        let import_worker_bin = compile_macho(&bin_dir, "acacia-import-worker");
        std::fs::create_dir_all(root.join("samples")).unwrap();
        std::fs::write(root.join("samples/readme.txt"), b"template\n").unwrap();
        let manifest_path = root.join("editor-package-build.json");
        std::fs::write(&manifest_path, b"{}").unwrap();
        let app_dir = root.join("target/dev-app/acacia.app");
        stage_macos_acacia_bundle(
            &app_dir,
            AcaciaBundleStage {
                root,
                launcher_bin: &launcher_bin,
                editor_bin: &editor_bin,
                cli_bin: &cli_bin,
                import_worker_bin: &import_worker_bin,
                dotnet_config: "Debug",
                manifest_path: &manifest_path,
                artifacts: &[],
            },
        )
        .unwrap();
        // The staged entry is a symlink, the invariant the packaging step must
        // resolve.
        assert!(
            std::fs::symlink_metadata(app_dir.join("Contents/MacOS/acacia"))
                .unwrap()
                .file_type()
                .is_symlink()
        );

        let options = MacosPackageOptions {
            signing_identity: "-",
            notarize_profile: None,
        };
        let dmg = package_macos_app(root, &app_dir, &options).unwrap();

        // The shippable, signed `.app` holds real files, not symlinks.
        let signed_app = root.join("target/dev-package/macos/acacia.app");
        for entry in [
            "Contents/MacOS/acacia",
            "Contents/MacOS/acacia-launcher",
            "Contents/MacOS/acacia-editor-shell",
            "Contents/MacOS/acacia-cli",
            "Contents/MacOS/acacia-import-worker",
        ] {
            let meta = std::fs::symlink_metadata(signed_app.join(entry)).unwrap();
            assert!(
                meta.file_type().is_file(),
                "{entry} must be a real file in the packaged app, not a symlink"
            );
        }

        // The deep signature verifies, including the extra nested executables.
        let verify = Command::new("codesign")
            .args(["--verify", "--deep", "--strict", "--verbose=2"])
            .arg(&signed_app)
            .status()
            .expect("run codesign --verify");
        assert!(verify.success(), "codesign --verify --deep failed");

        // The hardened runtime and the engine entitlements are actually on the
        // signature.
        let display = Command::new("codesign")
            .args(["--display", "--entitlements", "-", "--verbose=2"])
            .arg(signed_app.join("Contents/MacOS/acacia"))
            .output()
            .expect("run codesign --display");
        let entitlements = String::from_utf8_lossy(&display.stdout);
        assert!(
            entitlements.contains("com.apple.security.cs.allow-jit"),
            "the signed engine executable must carry the JIT entitlement"
        );

        // The DMG exists, is named from the shared version, and verifies.
        assert_eq!(dmg, root.join("target/dev-package/acacia-0.1.0-macos.dmg"));
        assert!(dmg.is_file());
        let dmg_signature = Command::new("codesign")
            .args(["--verify", "--strict", "--verbose=2"])
            .arg(&dmg)
            .status()
            .expect("run codesign --verify on DMG");
        assert!(dmg_signature.success(), "DMG codesign verification failed");
        let dmg_verify = Command::new("hdiutil")
            .arg("verify")
            .arg(&dmg)
            .status()
            .expect("run hdiutil verify");
        assert!(dmg_verify.success(), "hdiutil verify failed");
    }

    /// Linux/CLI packaging is platform-neutral (tar), so it runs on the macOS
    /// test host. Proves the tarball carries real files with their executable
    /// bits under a single top-level versioned directory, with no binary staged
    /// as a symlink.
    #[cfg(unix)]
    #[test]
    fn tarball_has_versioned_dir_real_exec_files_and_no_symlinks() {
        use std::os::unix::fs::PermissionsExt;
        use std::process::Command;

        use super::super::stage::stage_cli_bundle;
        use acacia_engine_packages::BundleArtifact;

        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let bin_dir = root.join("target/release");
        std::fs::create_dir_all(&bin_dir).unwrap();
        let cli_bin = bin_dir.join("acacia");
        let import_worker_bin = bin_dir.join("acacia-import-worker");
        std::fs::write(&cli_bin, b"#!/bin/sh\nexit 0\n").unwrap();
        std::fs::write(&import_worker_bin, b"#!/bin/sh\nexit 0\n").unwrap();
        std::fs::set_permissions(&cli_bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::set_permissions(&import_worker_bin, std::fs::Permissions::from_mode(0o755))
            .unwrap();
        std::fs::create_dir_all(root.join("samples")).unwrap();
        std::fs::write(root.join("samples/readme.txt"), b"template\n").unwrap();
        let bundle_dir = root.join("target/dev-bundle/acacia-fedora");
        stage_cli_bundle(
            root,
            &bundle_dir,
            &cli_bin,
            &import_worker_bin,
            "Debug",
            &[BundleArtifact::Cli],
        )
        .unwrap();
        // The staged CLI is a symlink, the invariant the packaging step resolves.
        assert!(std::fs::symlink_metadata(bundle_dir.join("bin/acacia"))
            .unwrap()
            .file_type()
            .is_symlink());

        let tarball = package_tarball(root, &bundle_dir, DesktopTargetPlatform::Fedora).unwrap();
        assert_eq!(
            tarball,
            root.join("target/dev-package/acacia-0.1.0-fedora.tar.gz")
        );
        assert!(tarball.is_file());

        // Every entry lives under the single top-level versioned directory and
        // no entry is a symlink (`tar -tv` marks symlinks with a leading `l`).
        let listing = Command::new("tar")
            .args(["-tvf"])
            .arg(&tarball)
            .output()
            .expect("run tar -tv");
        assert!(listing.status.success());
        let listing = String::from_utf8_lossy(&listing.stdout);
        let mut saw_cli = false;
        let mut saw_import_worker = false;
        for line in listing.lines() {
            let name = line.split_whitespace().last().unwrap_or_default();
            if name.is_empty() {
                continue;
            }
            assert!(
                name.starts_with("acacia-0.1.0/"),
                "every archive entry must sit under the versioned top-level dir: {name}"
            );
            assert!(
                !line.starts_with('l'),
                "no bundle entry may be archived as a symlink: {line}"
            );
            if name == "acacia-0.1.0/bin/acacia" {
                saw_cli = true;
            } else if name == "acacia-0.1.0/bin/acacia-import-worker" {
                saw_import_worker = true;
            }
        }
        assert!(saw_cli, "the CLI binary must be in the archive");
        assert!(
            saw_import_worker,
            "the import worker binary must be in the archive"
        );

        // Extract and confirm the CLI is a real file with its executable bit.
        let extract_dir = root.join("extract");
        std::fs::create_dir_all(&extract_dir).unwrap();
        let extract = Command::new("tar")
            .args(["-xzf"])
            .arg(&tarball)
            .arg("-C")
            .arg(&extract_dir)
            .status()
            .expect("run tar -xz");
        assert!(extract.success());
        let extracted_cli = extract_dir.join("acacia-0.1.0/bin/acacia");
        let extracted_worker = extract_dir.join("acacia-0.1.0/bin/acacia-import-worker");
        let meta = std::fs::symlink_metadata(&extracted_cli).unwrap();
        assert!(
            meta.file_type().is_file(),
            "the extracted CLI must be a real file, not a symlink"
        );
        assert_ne!(
            meta.permissions().mode() & 0o111,
            0,
            "the extracted CLI must keep its executable bit"
        );
        let worker_meta = std::fs::symlink_metadata(&extracted_worker).unwrap();
        assert!(worker_meta.file_type().is_file());
        assert_ne!(worker_meta.permissions().mode() & 0o111, 0);
    }
}
