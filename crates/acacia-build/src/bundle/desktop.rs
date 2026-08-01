#[cfg(target_os = "macos")]
use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use super::{copy_optional_dir, executable_parent_payload};

/// Bundle a game build into a macOS .app bundle.
pub fn bundle_macos(
    output_dir: &Path,
    app_name: &str,
    executable: &Path,
) -> Result<(), std::io::Error> {
    let bundle_name = format!("{}.app", app_name);
    replace_bundle_dir(output_dir, &bundle_name, |app_dir| {
        let contents = app_dir.join("Contents");
        let macos_dir = contents.join("MacOS");
        let resources = contents.join("Resources");

        std::fs::create_dir_all(&macos_dir)?;
        std::fs::create_dir_all(&resources)?;

        std::fs::copy(executable, macos_dir.join(app_name))?;
        copy_optional_dir(
            &executable_parent_payload(executable).join("data"),
            &resources.join("data"),
        )?;
        copy_optional_dir(
            &executable_parent_payload(executable).join("scripts"),
            &resources.join("scripts"),
        )?;

        let plist = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleExecutable</key>
    <string>{name}</string>
    <key>CFBundleIdentifier</key>
    <string>com.acacia.{id}</string>
    <key>CFBundleName</key>
    <string>{name}</string>
    <key>CFBundleVersion</key>
    <string>1.0</string>
</dict>
</plist>"#,
            name = app_name,
            id = app_name.to_lowercase(),
        );
        std::fs::write(contents.join("Info.plist"), plist)?;
        ad_hoc_sign_macos_bundle(app_dir, &macos_dir.join(app_name))?;

        Ok(())
    })
}

#[cfg(target_os = "macos")]
fn ad_hoc_sign_macos_bundle(app_dir: &Path, executable: &Path) -> Result<(), std::io::Error> {
    if !is_macho(executable)? {
        return Ok(());
    }

    let output = std::process::Command::new("codesign")
        .args(["--force", "--deep", "--sign", "-"])
        .arg(app_dir)
        .output()?;
    if output.status.success() {
        return Ok(());
    }

    Err(std::io::Error::other(format!(
        "codesign failed for {}: {}",
        app_dir.display(),
        String::from_utf8_lossy(&output.stderr).trim()
    )))
}

#[cfg(not(target_os = "macos"))]
fn ad_hoc_sign_macos_bundle(_app_dir: &Path, _executable: &Path) -> Result<(), std::io::Error> {
    Ok(())
}

#[cfg(target_os = "macos")]
fn is_macho(path: &Path) -> Result<bool, std::io::Error> {
    let mut file = std::fs::File::open(path)?;
    let mut magic = [0u8; 4];
    match file.read_exact(&mut magic) {
        Ok(()) => Ok(is_macho_magic(magic)),
        Err(err) if err.kind() == std::io::ErrorKind::UnexpectedEof => Ok(false),
        Err(err) => Err(err),
    }
}

#[cfg(any(target_os = "macos", test))]
fn is_macho_magic(magic: [u8; 4]) -> bool {
    matches!(
        magic,
        [0xFE, 0xED, 0xFA, 0xCE]
            | [0xCE, 0xFA, 0xED, 0xFE]
            | [0xFE, 0xED, 0xFA, 0xCF]
            | [0xCF, 0xFA, 0xED, 0xFE]
            | [0xCA, 0xFE, 0xBA, 0xBE]
            | [0xBE, 0xBA, 0xFE, 0xCA]
            | [0xCA, 0xFE, 0xBA, 0xBF]
            | [0xBF, 0xBA, 0xFE, 0xCA]
    )
}

/// Bundle a game build for Windows.
pub fn bundle_windows(
    output_dir: &Path,
    app_name: &str,
    executable: &Path,
) -> Result<(), std::io::Error> {
    replace_bundle_dir(output_dir, app_name, |bundle_dir| {
        std::fs::copy(executable, bundle_dir.join(format!("{}.exe", app_name)))?;
        copy_optional_dir(
            &executable_parent_payload(executable).join("data"),
            &bundle_dir.join("data"),
        )?;
        copy_optional_dir(
            &executable_parent_payload(executable).join("scripts"),
            &bundle_dir.join("scripts"),
        )
    })
}

/// Bundle a game build for Linux.
pub fn bundle_linux(
    output_dir: &Path,
    app_name: &str,
    executable: &Path,
) -> Result<(), std::io::Error> {
    replace_bundle_dir(output_dir, app_name, |bundle_dir| {
        std::fs::copy(executable, bundle_dir.join(app_name))?;
        copy_optional_dir(
            &executable_parent_payload(executable).join("data"),
            &bundle_dir.join("data"),
        )?;
        copy_optional_dir(
            &executable_parent_payload(executable).join("scripts"),
            &bundle_dir.join("scripts"),
        )?;

        let script = format!("#!/bin/sh\ncd \"$(dirname \"$0\")\"\n./{}\n", app_name);
        let script_path = bundle_dir.join("launch.sh");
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

fn replace_bundle_dir(
    output_dir: &Path,
    bundle_name: &str,
    populate: impl FnOnce(&Path) -> Result<(), std::io::Error>,
) -> Result<(), std::io::Error> {
    static NEXT_STAGING_ID: AtomicU64 = AtomicU64::new(0);

    std::fs::create_dir_all(output_dir)?;
    let id = NEXT_STAGING_ID.fetch_add(1, Ordering::Relaxed);
    let unique = format!("{}-{id}", std::process::id());
    let staging = output_dir.join(format!(".{bundle_name}.staging-{unique}"));
    let backup = output_dir.join(format!(".{bundle_name}.backup-{unique}"));
    let destination = output_dir.join(bundle_name);

    std::fs::create_dir(&staging)?;
    if let Err(error) = populate(&staging) {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(error);
    }

    let had_previous = destination.exists();
    if had_previous {
        if let Err(error) = std::fs::rename(&destination, &backup) {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(error);
        }
    }
    if let Err(error) = std::fs::rename(&staging, &destination) {
        if had_previous {
            if let Err(restore_error) = std::fs::rename(&backup, &destination) {
                return Err(std::io::Error::new(
                    restore_error.kind(),
                    format!(
                        "failed to install bundle ({error}) and restore the previous bundle: {restore_error}"
                    ),
                ));
            }
        }
        let _ = std::fs::remove_dir_all(&staging);
        return Err(error);
    }
    if had_previous {
        std::fs::remove_dir_all(backup)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_macho_magics() {
        assert!(is_macho_magic([0xCF, 0xFA, 0xED, 0xFE]));
        assert!(is_macho_magic([0xCA, 0xFE, 0xBA, 0xBE]));
        assert!(!is_macho_magic([b'M', b'Z', 0x90, 0x00]));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_bundle_is_valid_after_resources_are_staged() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("main.c");
        let executable = temp.path().join("test-game");
        std::fs::write(&source, "int main(void) { return 0; }\n").unwrap();
        let status = std::process::Command::new("cc")
            .arg(&source)
            .arg("-o")
            .arg(&executable)
            .status()
            .unwrap();
        assert!(status.success());

        let linked = temp.path().join("linked");
        std::fs::create_dir_all(linked.join("data")).unwrap();
        std::fs::copy(&executable, linked.join("TestGame")).unwrap();
        std::fs::write(linked.join("data/catalog.bin"), "catalog").unwrap();

        let output = temp.path().join("bundle");
        bundle_macos(&output, "TestGame", &linked.join("TestGame")).unwrap();
        let app = output.join("TestGame.app");
        let verify = std::process::Command::new("codesign")
            .args(["--verify", "--deep", "--strict"])
            .arg(&app)
            .status()
            .unwrap();
        assert!(verify.success());
    }
}
