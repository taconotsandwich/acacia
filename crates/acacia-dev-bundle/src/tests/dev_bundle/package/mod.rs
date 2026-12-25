use super::*;
use crate::dev_bundle::stage::checkout::engine_checkout;

#[test]
fn detects_macho_and_universal_magics_but_not_managed_or_text() {
    // Thin arm64 image (MH_MAGIC_64, little-endian on disk) and a universal
    // binary (FAT_MAGIC) are Mach-O.
    assert!(is_macho_magic([0xCF, 0xFA, 0xED, 0xFE]));
    assert!(is_macho_magic([0xCA, 0xFE, 0xBA, 0xBE]));
    assert!(is_macho_magic([0xCA, 0xFE, 0xBA, 0xBF]));
    // A managed PE assembly (`MZ…`) and plain text are not.
    assert!(!is_macho_magic([b'M', b'Z', 0x90, 0x00]));
    assert!(!is_macho_magic(*b"{\n  "));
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

#[test]
fn collect_macho_files_finds_nested_images_and_skips_other_regular_files() {
    let temp = tempfile::tempdir().unwrap();
    let nested = temp.path().join("Contents").join("MacOS");
    std::fs::create_dir_all(&nested).unwrap();
    let image = nested.join("acacia");
    std::fs::write(&image, [0xCF, 0xFA, 0xED, 0xFE, 0x07, 0x00, 0x00, 0x01]).unwrap();
    std::fs::write(temp.path().join("Contents").join("Info.plist"), b"<plist/>").unwrap();
    std::fs::write(nested.join("Engine.dll"), [b'M', b'Z', 0x90, 0x00]).unwrap();

    let mut found = Vec::new();
    collect_macho_files(temp.path(), &mut found).unwrap();
    assert_eq!(found, vec![image]);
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

/// Stage a full macOS `.app` with the existing helpers, which materialize
/// binaries as symlinks.
#[cfg(target_os = "macos")]
fn stage_signable_app(root: &Path) -> PathBuf {
    use super::super::{
        dotnet::ManagedBuild,
        stage::{AcaciaBundleStage, stage_macos_acacia_bundle},
    };

    let bin_dir = root.join("target/release");
    std::fs::create_dir_all(&bin_dir).unwrap();
    let launcher_bin = compile_macho(&bin_dir, "acacia-launcher-app");
    let editor_bin = compile_macho(&bin_dir, "acacia-editor-app");
    let play_child_bin = compile_macho(&bin_dir, "acacia-play-child");
    let cli_bin = compile_macho(&bin_dir, "acacia");
    let import_worker_bin = compile_macho(&bin_dir, "acacia-import-worker");
    let identity = engine_checkout(root);
    std::fs::write(root.join("samples/readme.txt"), b"template\n").unwrap();
    let manifest_path = root.join("editor-package-build.json");
    std::fs::write(&manifest_path, b"{}").unwrap();
    let app_dir = super::super::macos_app_dir(&root.join("target"));
    stage_macos_acacia_bundle(
        &app_dir,
        AcaciaBundleStage {
            identity: &identity,
            root,
            launcher_bin: &launcher_bin,
            editor_bin: &editor_bin,
            editor_payload: &crate::dev_bundle::project::fixture_payload(root),
            launcher_payload: &crate::dev_bundle::project::fixture_payload(root),
            play_child_bin: &play_child_bin,
            cli_bin: &cli_bin,
            import_worker_bin: &import_worker_bin,
            managed: ManagedBuild {
                config: "Debug",
                defines: "",
            },
            test_runtime: Path::new("libacacia_runtime.so"),
            manifest_path: &manifest_path,
            artifacts: &[],
        },
    )
    .unwrap();
    app_dir
}

/// Stage a full macOS `.app`, then package it ad-hoc. Proves the packaging
/// step:
///   - deep-copies the staged tree into real files (no symlinks survive), so
///     the shippable `.app` is signable and archivable;
///   - signs the nested editor helper before the outer app such that
///     `codesign --verify --deep --strict` passes;
///   - produces a signed DMG that both `codesign` and `hdiutil` verify.
#[cfg(target_os = "macos")]
#[test]
fn ad_hoc_packaging_deep_signs_real_files_and_builds_a_verifiable_dmg() {
    use std::process::Command;

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let app_dir = stage_signable_app(root);
    // Authored applications keep their installed executable beside their assets.
    assert!(
        std::fs::symlink_metadata(app_dir.join("Contents/MacOS/acacia-launcher-app"))
            .unwrap()
            .file_type()
            .is_file()
    );

    let options = MacosPackageOptions {
        signing_identity: "-",
        notarize_profile: None,
    };
    let dmg = package_macos_app(&root.join("target"), &app_dir, &options).unwrap();

    // The shippable, signed `.app` holds real files, not symlinks.
    let signed_app = root.join("target/dev-package/macos.noindex/acacia.app");
    for entry in [
        "Contents/MacOS/acacia-launcher-app",
        "Contents/Library/Helpers/Acacia Editor.app/Contents/MacOS/acacia-editor-app",
        "Contents/Library/Helpers/Acacia Editor.app/Contents/MacOS/acacia-play-child",
        "Contents/MacOS/acacia",
        "Contents/MacOS/acacia-import-worker",
    ] {
        let meta = std::fs::symlink_metadata(signed_app.join(entry)).unwrap();
        assert!(
            meta.file_type().is_file(),
            "{entry} must be a real file in the packaged app, not a symlink"
        );
    }

    // The nested helper has its own valid bundle signature before the outer
    // bundle seal is verified.
    let editor_helper_app = macos_editor_helper_app_path(&signed_app);
    let helper_verify = Command::new("codesign")
        .args(["--verify", "--strict", "--verbose=2"])
        .arg(&editor_helper_app)
        .status()
        .expect("run codesign --verify on editor helper");
    assert!(helper_verify.success(), "editor helper signature failed");

    // The deep outer signature verifies, including the nested helper app.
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
        .arg(signed_app.join("Contents/MacOS/acacia-launcher-app"))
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

/// A dev install copies the staged `.app`, whose binaries are symlinks, into
/// real files and seals the copy. Signing it inside out with the dev
/// identifiers leaves a bundle that `codesign --verify --deep --strict`
/// accepts, ownership marker included, while the staged bundle keeps its
/// symlinks.
#[cfg(target_os = "macos")]
#[test]
fn an_installed_copy_of_the_staged_app_seals_and_verifies_ad_hoc() {
    use std::process::Command;

    use super::super::sign::DevSigner;

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let app_dir = stage_signable_app(root);
    let payload = root.join("slot/payload");
    std::fs::create_dir_all(payload.parent().unwrap()).unwrap();
    crate::install_copy::copy_path_following_file_links(&app_dir, &payload).unwrap();
    std::fs::write(payload.join("Contents/Resources/.acacia-dev-bundle-owner"), b"token\n").unwrap();

    DevSigner::new(&root.join("target"), "-".to_string())
        .unwrap()
        .seal_app(&payload)
        .unwrap();

    let verify = Command::new("codesign")
        .args(["--verify", "--deep", "--strict", "--verbose=2"])
        .arg(&payload)
        .status()
        .expect("run codesign --verify");
    assert!(verify.success(), "codesign --verify --deep --strict failed");
    for (code, identifier) in [
        (payload.clone(), "dev.acacia"),
        (macos_editor_helper_app_path(&payload), "dev.acacia.editor"),
        (payload.join("Contents/MacOS/acacia"), "dev.acacia.cli"),
    ] {
        let display = Command::new("codesign")
            .args(["--display", "--verbose=2"])
            .arg(&code)
            .output()
            .expect("run codesign --display");
        let details = String::from_utf8_lossy(&display.stderr);
        assert!(
            details.contains(&format!("Identifier={identifier}\n")),
            "{} must be signed as {identifier}: {details}",
            code.display()
        );
    }
    assert!(
        std::fs::symlink_metadata(app_dir.join("Contents/MacOS/acacia"))
            .unwrap()
            .file_type()
            .is_symlink()
    );
}

/// The install's signing check signs a throwaway file with the chosen
/// identity before the build: ad hoc signs offline, an identity the keychain
/// lacks is refused by name, and neither leaves the probe behind.
#[cfg(target_os = "macos")]
#[test]
fn the_signing_check_refuses_an_identity_codesign_cannot_use() {
    let temp = tempfile::tempdir().unwrap();
    let output = temp.path();
    let probe = package_root(output).join("signing-check");
    let ad_hoc = MacosPackageOptions {
        signing_identity: "-",
        notarize_profile: None,
    };
    check_signing_identity(output, &ad_hoc).unwrap();
    assert!(!probe.exists());

    let missing = MacosPackageOptions {
        signing_identity: "Acacia Signing Check Missing Identity",
        notarize_profile: None,
    };
    let error = check_signing_identity(output, &missing).unwrap_err();
    assert!(
        matches!(
            error,
            BundleError::SigningIdentityFailed { ref identity, .. }
                if identity == "Acacia Signing Check Missing Identity"
        ),
        "{error}"
    );
    assert!(!probe.exists());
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

    use super::super::{
        dotnet::ManagedBuild,
        stage::{CliBundleStage, stage_cli_bundle},
    };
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
    std::fs::set_permissions(&import_worker_bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    let identity = engine_checkout(root);
    std::fs::write(root.join("samples/readme.txt"), b"template\n").unwrap();
    let bundle_dir = root.join("target/dev-bundle/acacia-fedora");
    stage_cli_bundle(
        &bundle_dir,
        CliBundleStage {
            identity: &identity,
            root,
            cli_bin: &cli_bin,
            import_worker_bin: &import_worker_bin,
            managed: ManagedBuild {
                config: "Debug",
                defines: "",
            },
            test_runtime: Path::new("libacacia_runtime.so"),
            artifacts: &[BundleArtifact::Cli],
        },
    )
    .unwrap();
    // The staged CLI is a symlink, the invariant the packaging step resolves.
    assert!(
        std::fs::symlink_metadata(bundle_dir.join("bin/acacia"))
            .unwrap()
            .file_type()
            .is_symlink()
    );

    let tarball = package_tarball(&root.join("target"), &bundle_dir, TargetPlatform::Fedora).unwrap();
    assert_eq!(tarball, root.join("target/dev-package/acacia-0.1.0-fedora.tar.gz"));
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
    assert!(saw_import_worker, "the import worker binary must be in the archive");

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
    assert_eq!(
        acacia_engine_identity::capture::read(&extract_dir.join("acacia-0.1.0/resources/engine-build.json")).unwrap(),
        identity
    );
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
    if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        let nasm = Command::new(extract_dir.join("acacia-0.1.0/lib/nasm/nasm"))
            .arg("-v")
            .output()
            .expect("run the archived nasm");
        assert!(nasm.status.success());
        assert!(extract_dir.join("acacia-0.1.0/lib/nasm/LICENSE").is_file());
    }
    let worker_meta = std::fs::symlink_metadata(&extracted_worker).unwrap();
    assert!(worker_meta.file_type().is_file());
    assert_ne!(worker_meta.permissions().mode() & 0o111, 0);
}

#[test]
fn package_macos_app_rejects_missing_app_or_host_tools() {
    let temp = tempfile::tempdir().unwrap();
    let options = MacosPackageOptions {
        signing_identity: "-",
        notarize_profile: None,
    };
    let result = package_macos_app(temp.path(), &temp.path().join("missing.app"), &options);
    assert!(result.is_err());
}

#[test]
fn notarize_skips_without_profile_and_fails_with_unconfigured_profile() {
    let temp = tempfile::tempdir().unwrap();
    let dmg = temp.path().join("missing.dmg");
    let skipped = MacosPackageOptions {
        signing_identity: "-",
        notarize_profile: None,
    };
    notarize(temp.path(), &skipped, &dmg).unwrap();

    let requested = MacosPackageOptions {
        signing_identity: "Developer ID Application: Acacia",
        notarize_profile: Some("acacia-missing-notarize-profile"),
    };
    assert!(notarize(temp.path(), &requested, &dmg).is_err());
}
