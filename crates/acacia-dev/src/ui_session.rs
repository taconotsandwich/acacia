use std::{env, ffi::OsStr};

use super::verify::UiPlatform;

pub(super) fn ui_session_unavailable(platform: UiPlatform) -> Option<String> {
    match platform {
        UiPlatform::LinuxKde => linux_kde_session_unavailable(),
        UiPlatform::MacOs => macos_gui_session_unavailable(),
    }
}

pub(super) fn linux_kde_session_unavailable() -> Option<String> {
    if !cfg!(all(
        target_os = "linux",
        target_arch = "x86_64",
        target_env = "gnu"
    )) {
        return Some(format!(
            "Linux UI validation requires x86_64 GNU/Linux, not {} {}",
            env::consts::OS,
            env::consts::ARCH
        ));
    }

    let display = os_env("DISPLAY");
    let wayland = os_env("WAYLAND_DISPLAY");
    let runtime = os_env("XDG_RUNTIME_DIR");
    let desktop = string_env("XDG_CURRENT_DESKTOP");
    let session_type = string_env("XDG_SESSION_TYPE");
    linux_kde_session_unavailable_from(
        display.as_deref(),
        wayland.as_deref(),
        runtime.as_deref(),
        desktop.as_deref(),
        session_type.as_deref(),
    )
}

pub(super) fn linux_kde_session_unavailable_from(
    display: Option<&OsStr>,
    wayland: Option<&OsStr>,
    runtime: Option<&OsStr>,
    desktop: Option<&str>,
    session_type: Option<&str>,
) -> Option<String> {
    if display.is_none() && wayland.is_none() {
        return Some("no DISPLAY or WAYLAND_DISPLAY in this session".to_string());
    }
    if runtime.is_none() {
        return Some("no XDG_RUNTIME_DIR for the user session bus".to_string());
    }
    let desktop = desktop.unwrap_or_default();
    if !desktop.to_ascii_lowercase().contains("kde") {
        return Some(format!(
            "XDG_CURRENT_DESKTOP is {desktop:?}, expected KDE/Plasma for strict UI validation"
        ));
    }
    if wayland.is_some()
        && !matches!(session_type, Some(value) if value.eq_ignore_ascii_case("wayland"))
    {
        return Some(format!(
            "WAYLAND_DISPLAY is set but XDG_SESSION_TYPE is {:?}, expected wayland for KDE Wayland validation",
            session_type.unwrap_or("")
        ));
    }
    None
}

pub(super) fn macos_gui_session_unavailable() -> Option<String> {
    if !cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        return Some(format!(
            "macOS UI validation requires Apple Silicon macOS, not {} {}",
            env::consts::OS,
            env::consts::ARCH
        ));
    }

    let ssh_connection = string_env("SSH_CONNECTION");
    let home = os_env("HOME");
    let tmpdir = os_env("TMPDIR");
    let cf_user_text_encoding = os_env("__CF_USER_TEXT_ENCODING");
    macos_gui_session_unavailable_from(
        ssh_connection.as_deref(),
        home.as_deref(),
        tmpdir.as_deref(),
        cf_user_text_encoding.as_deref(),
    )
}

pub(super) fn macos_gui_session_unavailable_from(
    ssh_connection: Option<&str>,
    home: Option<&OsStr>,
    tmpdir: Option<&OsStr>,
    cf_user_text_encoding: Option<&OsStr>,
) -> Option<String> {
    if home.is_none() {
        return Some("HOME is not set for the macOS GUI user".to_string());
    }
    if tmpdir.is_none() {
        return Some("TMPDIR is not set for the macOS GUI user".to_string());
    }
    if cf_user_text_encoding.is_none() {
        if ssh_connection.is_some() {
            return Some(
                "SSH_CONNECTION is set and __CF_USER_TEXT_ENCODING is missing; the logged-in macOS GUI session is not visible"
                    .to_string(),
            );
        }
        return Some(
            "__CF_USER_TEXT_ENCODING is missing; AppKit-style GUI session is not visible"
                .to_string(),
        );
    }
    None
}

fn os_env(key: &str) -> Option<std::ffi::OsString> {
    env::var_os(key).filter(|value| !value.is_empty())
}

fn string_env(key: &str) -> Option<String> {
    env::var(key).ok().filter(|value| !value.is_empty())
}
