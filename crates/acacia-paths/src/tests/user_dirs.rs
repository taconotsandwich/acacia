use std::ffi::OsString;
use std::path::{Path, PathBuf};

use super::{PlatformDirs, non_empty_path};
use crate::{AcaciaPathError, AcaciaPaths, install, macos_logs_dir};

#[test]
fn non_empty_path_rejects_missing_and_empty_values() {
    assert_eq!(non_empty_path(None), None);
    assert_eq!(non_empty_path(Some(OsString::new())), None);
    assert_eq!(
        non_empty_path(Some(OsString::from("/home/alice"))),
        Some(PathBuf::from("/home/alice"))
    );
}

#[test]
fn xdg_uses_absolute_overrides_even_without_home() {
    #[cfg(unix)]
    let (data, config, state, cache) = ("/xdg/data", "/xdg/config", "/xdg/state", "/xdg/cache");
    #[cfg(windows)]
    let (data, config, state, cache) = ("C:\\xdg\\data", "C:\\xdg\\config", "C:\\xdg\\state", "C:\\xdg\\cache");

    let resolved = PlatformDirs::from_xdg(
        None,
        Some(OsString::from(data)),
        Some(OsString::from(config)),
        Some(OsString::from(state)),
        Some(OsString::from(cache)),
    );

    assert_eq!(resolved.home, None);
    assert_eq!(resolved.data, Some(PathBuf::from(data)));
    assert_eq!(resolved.data_local, Some(PathBuf::from(data)));
    assert_eq!(resolved.config_local, Some(PathBuf::from(config)));
    assert_eq!(resolved.state, Some(PathBuf::from(state)));
    assert_eq!(resolved.cache, Some(PathBuf::from(cache)));
}

#[test]
fn xdg_ignores_unset_empty_and_relative_paths_in_favor_of_home() {
    let home = PathBuf::from("/home/alice");
    for invalid in [
        None,
        Some(OsString::new()),
        Some(OsString::from("relative")),
        Some(OsString::from("./relative")),
        Some(OsString::from("../relative")),
    ] {
        let resolved = PlatformDirs::from_xdg(
            Some(home.clone()),
            invalid.clone(),
            invalid.clone(),
            invalid.clone(),
            invalid.clone(),
        );
        assert_eq!(resolved.data, Some(home.join(".local/share")));
        assert_eq!(resolved.data_local, Some(home.join(".local/share")));
        assert_eq!(resolved.config_local, Some(home.join(".config")));
        assert_eq!(resolved.state, Some(home.join(".local/state")));
        assert_eq!(resolved.cache, Some(home.join(".cache")));

        let without_home = PlatformDirs::from_xdg(None, invalid.clone(), invalid.clone(), invalid.clone(), invalid);
        assert_eq!(without_home, PlatformDirs::default());
    }
}

#[test]
fn apple_layout_derives_application_support_caches_and_logs_from_home() {
    let home = PathBuf::from("/Users/alice");
    let resolved = PlatformDirs::from_apple_home(Some(home.clone()));
    let app_support = home.join("Library").join("Application Support");

    assert_eq!(resolved.home, Some(home.clone()));
    assert_eq!(resolved.data, Some(app_support.clone()));
    assert_eq!(resolved.data_local, Some(app_support.clone()));
    assert_eq!(resolved.config_local, Some(app_support));
    assert_eq!(resolved.state, None);
    assert_eq!(resolved.cache, Some(home.join("Library").join("Caches")));
    assert_eq!(
        macos_logs_dir(Path::new("/fallback/state"), resolved.home.as_deref()),
        home.join("Library").join("Logs").join("acacia")
    );

    assert_eq!(PlatformDirs::from_apple_home(None), PlatformDirs::default());
    assert_eq!(
        macos_logs_dir(Path::new("/fallback/state"), None),
        Path::new("/fallback/state/logs")
    );
}

#[test]
fn windows_layout_separates_roaming_and_local_known_folders() {
    let profile = PathBuf::from("C:/Users/Alice");
    let roaming = PathBuf::from("C:/Users/Alice/AppData/Roaming");
    let local = PathBuf::from("C:/Users/Alice/AppData/Local");
    let resolved =
        PlatformDirs::from_windows_known_folders(Some(profile.clone()), Some(roaming.clone()), Some(local.clone()));

    assert_eq!(resolved.home, Some(profile));
    assert_eq!(resolved.data, Some(roaming));
    assert_eq!(resolved.data_local, Some(local.clone()));
    assert_eq!(resolved.config_local, Some(local.clone()));
    assert_eq!(resolved.state, None);
    assert_eq!(resolved.cache, Some(local));
}

#[test]
fn discover_from_dirs_follows_fallback_chain_and_errors_when_all_missing() {
    assert!(matches!(
        AcaciaPaths::discover_from_dirs(&PlatformDirs::default(), None),
        Err(AcaciaPathError::MissingPlatformDirectory("user data"))
    ));

    let cache_only = PlatformDirs {
        cache: Some(PathBuf::from("/only-cache")),
        ..PlatformDirs::default()
    };
    let paths = AcaciaPaths::discover_from_dirs(&cache_only, None).unwrap();
    assert_eq!(paths.data_dir(), Path::new("/only-cache/acacia/data"));
    assert_eq!(paths.settings_dir(), Path::new("/only-cache/acacia/settings"));
    assert_eq!(paths.state_dir(), Path::new("/only-cache/acacia/state"));
    assert_eq!(paths.cache_dir(), Path::new("/only-cache/acacia"));

    let temp = tempfile::tempdir().unwrap();
    let bundle = install::Bundle::prefix(temp.path().join("install"));
    let bundle_cache = bundle.cache_dir().unwrap();
    std::fs::create_dir_all(&bundle_cache).unwrap();
    let installed = install::InstallLayout::Bundle(bundle);
    let with_bundle = AcaciaPaths::discover_from_dirs(&cache_only, Some(&installed)).unwrap();
    assert_eq!(with_bundle.cache_dir(), bundle_cache);
}

#[cfg(all(unix, not(any(target_os = "macos", target_os = "ios"))))]
#[test]
fn child_process_resolves_xdg_and_home_fallbacks_from_environment() {
    const CHILD: &str = "ACACIA_PATHS_XDG_ENV_FIXTURE";
    if let Some(mode) = std::env::var_os(CHILD) {
        if mode == "xdg" {
            let home = PathBuf::from(std::env::var_os("HOME").unwrap());
            let xdg_data = PathBuf::from(std::env::var_os("XDG_DATA_HOME").unwrap());
            let xdg_state = PathBuf::from(std::env::var_os("XDG_STATE_HOME").unwrap());

            assert_eq!(crate::home_dir(), Some(home.clone()));
            assert_eq!(crate::data_dir(), Some(xdg_data.clone()));

            let paths = AcaciaPaths::discover().unwrap();
            assert_eq!(paths.data_dir(), xdg_data.join("acacia/data"));
            assert_eq!(paths.settings_dir(), home.join(".config/acacia/settings"));
            assert_eq!(paths.state_dir(), xdg_state.join("acacia"));
            assert_eq!(paths.cache_dir(), home.join(".cache/acacia"));
            assert_eq!(paths.logs_dir(), xdg_state.join("acacia/logs"));
        } else if mode == "passwd" {
            #[cfg(not(target_os = "android"))]
            {
                let resolved = crate::home_dir().expect("passwd entry should supply a home directory");
                assert!(!resolved.as_os_str().is_empty());
            }
        } else {
            panic!("unexpected child mode: {mode:?}");
        }
        return;
    }

    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("home");
    let xdg_data = temp.path().join("xdg-data");
    let xdg_state = temp.path().join("xdg-state");

    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "user_dirs::tests::child_process_resolves_xdg_and_home_fallbacks_from_environment",
        ])
        .env(CHILD, "xdg")
        .env_remove("ACACIA_HOME")
        .env("HOME", &home)
        .env("XDG_DATA_HOME", &xdg_data)
        .env("XDG_CONFIG_HOME", "relative/config")
        .env("XDG_CACHE_HOME", "")
        .env("XDG_STATE_HOME", &xdg_state)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));

    let passwd_output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "user_dirs::tests::child_process_resolves_xdg_and_home_fallbacks_from_environment",
        ])
        .env(CHILD, "passwd")
        .env_remove("ACACIA_HOME")
        .env("HOME", "")
        .output()
        .unwrap();
    assert!(passwd_output.status.success(), "{passwd_output:?}");
    assert!(String::from_utf8_lossy(&passwd_output.stdout).contains("1 passed"));
}
