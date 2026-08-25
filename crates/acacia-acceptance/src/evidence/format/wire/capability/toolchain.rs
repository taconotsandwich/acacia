use std::path::Path;

use super::require_text;

pub(super) fn require_absolute_path(value: &str, field: &str) -> Result<(), String> {
    let bytes = value.as_bytes();
    let windows_drive = bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'/' | b'\\');
    let windows_unc = value.starts_with(r"\\") || value.starts_with("//");
    if Path::new(value).is_absolute() || windows_drive || windows_unc {
        Ok(())
    } else {
        Err(format!("{field} must be absolute"))
    }
}

pub(super) fn validate_android_facts(
    sdk_root: &str,
    ndk_root: &str,
    rustc_path: &str,
    target: &str,
) -> Result<(), String> {
    for (path, label) in [
        (sdk_root, "Android SDK root"),
        (ndk_root, "Android NDK root"),
        (rustc_path, "Android rustc path"),
    ] {
        require_text(path, label)?;
        require_absolute_path(path, label)?;
    }
    if target != "aarch64-linux-android" {
        return Err("Android toolchain target is not aarch64-linux-android".to_owned());
    }
    Ok(())
}

pub(super) fn validate_web_facts(rustc_path: &str, target: &str) -> Result<(), String> {
    require_text(rustc_path, "Web rustc path")?;
    require_absolute_path(rustc_path, "Web rustc path")?;
    if target != "wasm32-unknown-unknown" {
        return Err("Web toolchain target is not wasm32-unknown-unknown".to_owned());
    }
    Ok(())
}

pub(super) fn validate_bare_facts(
    rustup_path: &str,
    rustc_path: &str,
    llvm_nm_path: &str,
    target: &str,
) -> Result<(), String> {
    for (path, label) in [
        (rustup_path, "bare rustup path"),
        (rustc_path, "bare rustc path"),
        (llvm_nm_path, "bare llvm-nm path"),
    ] {
        require_text(path, label)?;
        require_absolute_path(path, label)?;
    }
    if target != "aarch64-unknown-none" {
        return Err("bare toolchain target is not aarch64-unknown-none".to_owned());
    }
    Ok(())
}
