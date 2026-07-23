use super::*;
use acacia_asset::TextureFormatOverride;

#[test]
fn parse_all_valid_platforms() {
    assert_eq!(
        "windows".parse::<TargetPlatform>().unwrap(),
        TargetPlatform::Windows
    );
    assert_eq!(
        "linux".parse::<TargetPlatform>().unwrap(),
        TargetPlatform::Linux
    );
    assert_eq!(
        "steamos".parse::<TargetPlatform>().unwrap(),
        TargetPlatform::SteamOS
    );
    assert_eq!(
        "fedora".parse::<TargetPlatform>().unwrap(),
        TargetPlatform::Fedora
    );
    assert_eq!(
        "ubuntu".parse::<TargetPlatform>().unwrap(),
        TargetPlatform::Ubuntu
    );
    assert_eq!(
        "macos".parse::<TargetPlatform>().unwrap(),
        TargetPlatform::MacOS
    );
    assert_eq!(
        "android".parse::<TargetPlatform>().unwrap(),
        TargetPlatform::Android
    );
    assert_eq!(
        "ios".parse::<TargetPlatform>().unwrap(),
        TargetPlatform::Ios
    );
    assert_eq!(
        "ios-sim".parse::<TargetPlatform>().unwrap(),
        TargetPlatform::IosSimulator
    );
    assert_eq!(
        "web".parse::<TargetPlatform>().unwrap(),
        TargetPlatform::Web
    );
}

#[test]
fn rejects_noncanonical_platform_tokens() {
    for value in [
        "win",
        "steam-os",
        "steamdeck",
        "steam-deck",
        "osx",
        "mac",
        "iossimulator",
        "ios-simulator",
        "browser",
        "Windows",
    ] {
        assert!(value.parse::<TargetPlatform>().is_err(), "{value}");
    }
}

#[test]
fn server_builds_are_limited_to_desktop_targets() {
    for target in [
        TargetPlatform::Windows,
        TargetPlatform::Linux,
        TargetPlatform::SteamOS,
        TargetPlatform::Fedora,
        TargetPlatform::Ubuntu,
        TargetPlatform::MacOS,
    ] {
        assert!(target.supports_server_build());
    }
    for target in [
        TargetPlatform::Android,
        TargetPlatform::Ios,
        TargetPlatform::IosSimulator,
        TargetPlatform::Web,
    ] {
        assert!(!target.supports_server_build());
    }
}

#[test]
fn native_host_identity_requires_platform_and_architecture() {
    assert!(TargetPlatform::Linux.matches_host_identity(TargetPlatform::Linux, "x86_64"));
    assert!(TargetPlatform::Ubuntu.matches_host_identity(TargetPlatform::Linux, "x86_64"));
    assert!(!TargetPlatform::Linux.matches_host_identity(TargetPlatform::Linux, "aarch64"));
    assert!(TargetPlatform::MacOS.matches_host_identity(TargetPlatform::MacOS, "aarch64"));
    assert!(!TargetPlatform::MacOS.matches_host_identity(TargetPlatform::MacOS, "x86_64"));
    assert!(!TargetPlatform::Windows.matches_host_identity(TargetPlatform::Linux, "x86_64"));
}

#[test]
fn native_host_detection_matches_compiling_architecture() {
    let platform = TargetPlatform::detect_host();
    let expected = (platform.architecture() == std::env::consts::ARCH).then_some(platform);
    assert_eq!(TargetPlatform::detect_native_host(), expected);
}

#[test]
fn unknown_target_errors_with_valid_list() {
    let err = "toaster".parse::<TargetPlatform>().unwrap_err();
    let msg = err.to_string();
    assert!(msg.contains("toaster"));
    assert!(msg.contains("Valid targets"));
}

#[test]
fn detect_host_returns_valid_platform() {
    let host = TargetPlatform::detect_host();
    assert!(!host.rust_target().is_empty());
    assert!(!host.dotnet_rid().is_empty());
}

#[test]
fn rust_target_mappings() {
    assert_eq!(
        TargetPlatform::Windows.rust_target(),
        "x86_64-pc-windows-gnu"
    );
    assert_eq!(
        TargetPlatform::Linux.rust_target(),
        "x86_64-unknown-linux-gnu"
    );
    assert_eq!(
        TargetPlatform::SteamOS.rust_target(),
        "x86_64-unknown-linux-gnu"
    );
    assert_eq!(
        TargetPlatform::Fedora.rust_target(),
        "x86_64-unknown-linux-gnu"
    );
    assert_eq!(
        TargetPlatform::Ubuntu.rust_target(),
        "x86_64-unknown-linux-gnu"
    );
    assert_eq!(TargetPlatform::MacOS.rust_target(), "aarch64-apple-darwin");
    assert_eq!(TargetPlatform::Ios.rust_target(), "aarch64-apple-ios");
    assert_eq!(
        TargetPlatform::IosSimulator.rust_target(),
        "aarch64-apple-ios-sim"
    );
    assert_eq!(TargetPlatform::Web.rust_target(), "wasm32-unknown-unknown");
}

#[test]
fn player_backend_is_fixed_by_target_platform() {
    assert_eq!(
        TargetPlatform::MacOS.graphics_backend(),
        GraphicsBackend::Metal
    );
    for target in [
        TargetPlatform::Windows,
        TargetPlatform::Linux,
        TargetPlatform::SteamOS,
        TargetPlatform::Fedora,
        TargetPlatform::Ubuntu,
        TargetPlatform::Android,
        TargetPlatform::Ios,
        TargetPlatform::IosSimulator,
        TargetPlatform::Web,
    ] {
        assert_eq!(target.graphics_backend(), GraphicsBackend::Wgpu);
    }
}

#[test]
fn windows_target_uses_one_gnu_abi_for_native_and_cross_builds() {
    assert_eq!(
        TargetPlatform::Windows.rust_target(),
        "x86_64-pc-windows-gnu"
    );
}

#[test]
fn dotnet_rid_mappings() {
    assert_eq!(TargetPlatform::Windows.dotnet_rid(), "win-x64");
    assert_eq!(TargetPlatform::Linux.dotnet_rid(), "linux-x64");
    assert_eq!(TargetPlatform::SteamOS.dotnet_rid(), "linux-x64");
    assert_eq!(TargetPlatform::Fedora.dotnet_rid(), "linux-x64");
    assert_eq!(TargetPlatform::Ubuntu.dotnet_rid(), "linux-x64");
    assert_eq!(TargetPlatform::MacOS.dotnet_rid(), "osx-arm64");
    assert_eq!(TargetPlatform::Android.dotnet_rid(), "linux-bionic-arm64");
    assert_eq!(TargetPlatform::Ios.dotnet_rid(), "ios-arm64");
    assert_eq!(
        TargetPlatform::IosSimulator.dotnet_rid(),
        "iossimulator-arm64"
    );
    assert_eq!(TargetPlatform::Web.dotnet_rid(), "browser-wasm");
}

#[test]
fn device_targets_require_nativeaot() {
    assert!(TargetPlatform::Android.requires_nativeaot());
    assert!(TargetPlatform::Ios.requires_nativeaot());
    assert!(TargetPlatform::IosSimulator.requires_nativeaot());
    assert!(!TargetPlatform::MacOS.requires_nativeaot());
    assert!(!TargetPlatform::Web.requires_nativeaot());
}

#[test]
fn profile_flags() {
    assert_eq!(BuildProfile::Dev.cargo_profile(), "dev");
    assert_eq!(BuildProfile::Release.cargo_profile(), "release");
}

#[test]
fn parse_profiles() {
    assert_eq!("dev".parse::<BuildProfile>().unwrap(), BuildProfile::Dev);
    assert_eq!(
        "release".parse::<BuildProfile>().unwrap(),
        BuildProfile::Release
    );
    for value in ["debug", "DEV", "DIST"] {
        assert!(value.parse::<BuildProfile>().is_err(), "{value}");
    }
}

#[test]
fn dist_profile_is_gone() {
    // The former `dist` profile was absorbed into `release` ([build.release]
    // carries its knobs). An explicit `dist` is an unknown profile — a clear
    // error, not a silent alias.
    let err = "dist".parse::<BuildProfile>().unwrap_err();
    let msg = err.to_string();
    assert!(msg.contains("unknown profile 'dist'"), "{msg}");
    assert!(msg.contains("dev, release"), "{msg}");
}

#[test]
fn unknown_profile_lists_valid_profiles() {
    let err = "profileo".parse::<BuildProfile>().unwrap_err();
    let msg = err.to_string();
    assert!(msg.contains("dev, release"), "{msg}");
    assert!(!msg.contains("dist"), "{msg}");
}

#[test]
fn desktop_platforms_produce_exact_targets() {
    let target = TargetPlatform::Windows.import_target(ImportRole::Client);
    assert_eq!(target.platform(), "windows");
    assert_eq!(target.texture_format(), TextureFormatOverride::Bc);
    assert_eq!(
        TargetPlatform::SteamOS
            .import_target(ImportRole::Client)
            .platform(),
        "steamos"
    );
    assert_eq!(
        TargetPlatform::Fedora
            .import_target(ImportRole::Client)
            .platform(),
        "fedora"
    );
    assert_eq!(
        TargetPlatform::Ubuntu
            .import_target(ImportRole::Client)
            .platform(),
        "ubuntu"
    );
}

#[test]
fn mobile_platform_produces_exact_target() {
    let target = TargetPlatform::Android.import_target(ImportRole::Client);
    assert_eq!(target.platform(), "android");
    assert_eq!(target.texture_format(), TextureFormatOverride::Astc);
}

#[test]
fn web_platform_produces_exact_target() {
    let target = TargetPlatform::Web.import_target(ImportRole::Client);
    assert_eq!(target.platform(), "web");
    assert_eq!(target.texture_format(), TextureFormatOverride::Original);
}
