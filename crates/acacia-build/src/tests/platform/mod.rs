use super::*;
use acacia_asset::{ImportRole, ImportTarget, TextureFormatOverride};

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
    assert_eq!(
        "bare".parse::<TargetPlatform>().unwrap(),
        TargetPlatform::Bare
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
        TargetPlatform::Bare,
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
    assert!(!TargetPlatform::Bare.matches_host_identity(TargetPlatform::Linux, "x86_64"));
}

#[test]
fn native_host_detection_matches_compiling_architecture() {
    let platform = TargetPlatform::detect_host();
    let expected =
        (platform.fixed_architecture() == Some(std::env::consts::ARCH)).then_some(platform);
    assert_eq!(TargetPlatform::detect_native_host(), expected);
}

#[test]
fn unknown_target_errors_with_valid_list() {
    let err = "toaster".parse::<TargetPlatform>().unwrap_err();
    let msg = err.to_string();
    assert_eq!(
        msg,
        "unknown target platform 'toaster'. Valid targets: windows, linux, macos, steamos, fedora, ubuntu, android, ios, ios-sim, web, bare"
    );
}

#[test]
fn detect_host_returns_valid_platform() {
    let host = TargetPlatform::detect_host();
    assert!(!host.fixed_rust_target().unwrap().is_empty());
    assert!(!host.dotnet_rid().unwrap().is_empty());
}

#[test]
fn rust_target_mappings() {
    assert_eq!(
        TargetPlatform::Windows.fixed_rust_target(),
        Some("x86_64-pc-windows-gnu")
    );
    assert_eq!(
        TargetPlatform::Linux.fixed_rust_target(),
        Some("x86_64-unknown-linux-gnu")
    );
    assert_eq!(
        TargetPlatform::SteamOS.fixed_rust_target(),
        Some("x86_64-unknown-linux-gnu")
    );
    assert_eq!(
        TargetPlatform::Fedora.fixed_rust_target(),
        Some("x86_64-unknown-linux-gnu")
    );
    assert_eq!(
        TargetPlatform::Ubuntu.fixed_rust_target(),
        Some("x86_64-unknown-linux-gnu")
    );
    assert_eq!(
        TargetPlatform::MacOS.fixed_rust_target(),
        Some("aarch64-apple-darwin")
    );
    assert_eq!(
        TargetPlatform::Ios.fixed_rust_target(),
        Some("aarch64-apple-ios")
    );
    assert_eq!(
        TargetPlatform::IosSimulator.fixed_rust_target(),
        Some("aarch64-apple-ios-sim")
    );
    assert_eq!(
        TargetPlatform::Web.fixed_rust_target(),
        Some("wasm32-unknown-unknown")
    );
}

#[test]
fn bare_has_no_fixed_triple_or_host_identity() {
    assert_eq!(TargetPlatform::Bare.fixed_rust_target(), None);
    assert_eq!(TargetPlatform::Bare.fixed_architecture(), None);
    assert!(!TargetPlatform::Bare.is_native_host());
    assert!(!TargetPlatform::Bare.matches_host_identity(TargetPlatform::Linux, "x86_64"));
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
    ] {
        assert_eq!(target.graphics_backend(), GraphicsBackend::Ash);
    }
    for target in [
        TargetPlatform::Android,
        TargetPlatform::Ios,
        TargetPlatform::IosSimulator,
        TargetPlatform::Web,
        TargetPlatform::Bare,
    ] {
        assert_eq!(target.graphics_backend(), GraphicsBackend::Wgpu);
    }
}

#[test]
fn desktop_tools_link_wgpu_next_to_the_native_backend() {
    assert_eq!(
        TargetPlatform::MacOS.linked_graphics_backends(ProjectKind::Tool),
        [GraphicsBackend::Metal, GraphicsBackend::Wgpu]
    );
    for target in [
        TargetPlatform::Windows,
        TargetPlatform::Linux,
        TargetPlatform::SteamOS,
        TargetPlatform::Fedora,
        TargetPlatform::Ubuntu,
    ] {
        assert_eq!(
            target.linked_graphics_backends(ProjectKind::Tool),
            [GraphicsBackend::Ash, GraphicsBackend::Wgpu]
        );
    }
    for target in [
        TargetPlatform::MacOS,
        TargetPlatform::Windows,
        TargetPlatform::Linux,
        TargetPlatform::Android,
        TargetPlatform::Ios,
        TargetPlatform::Web,
        TargetPlatform::Bare,
    ] {
        assert_eq!(
            target.linked_graphics_backends(ProjectKind::Runtime),
            [target.graphics_backend()]
        );
    }
}

#[test]
fn windows_target_uses_one_gnu_abi_for_native_and_cross_builds() {
    assert_eq!(
        TargetPlatform::Windows.fixed_rust_target(),
        Some("x86_64-pc-windows-gnu")
    );
}

#[test]
fn dotnet_rid_mappings() {
    assert_eq!(TargetPlatform::Windows.dotnet_rid(), Some("win-x64"));
    assert_eq!(TargetPlatform::Linux.dotnet_rid(), Some("linux-x64"));
    assert_eq!(TargetPlatform::SteamOS.dotnet_rid(), Some("linux-x64"));
    assert_eq!(TargetPlatform::Fedora.dotnet_rid(), Some("linux-x64"));
    assert_eq!(TargetPlatform::Ubuntu.dotnet_rid(), Some("linux-x64"));
    assert_eq!(TargetPlatform::MacOS.dotnet_rid(), Some("osx-arm64"));
    assert_eq!(
        TargetPlatform::Android.dotnet_rid(),
        Some("linux-bionic-arm64")
    );
    assert_eq!(TargetPlatform::Ios.dotnet_rid(), Some("ios-arm64"));
    assert_eq!(
        TargetPlatform::IosSimulator.dotnet_rid(),
        Some("iossimulator-arm64")
    );
    assert_eq!(TargetPlatform::Web.dotnet_rid(), Some("browser-wasm"));
    assert_eq!(TargetPlatform::Bare.dotnet_rid(), None);
}

#[test]
fn device_targets_require_nativeaot() {
    assert!(TargetPlatform::Android.requires_nativeaot());
    assert!(TargetPlatform::Ios.requires_nativeaot());
    assert!(TargetPlatform::IosSimulator.requires_nativeaot());
    assert!(!TargetPlatform::MacOS.requires_nativeaot());
    assert!(!TargetPlatform::Web.requires_nativeaot());
    assert!(!TargetPlatform::Bare.requires_nativeaot());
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
    let target = ImportTarget::standard("windows", ImportRole::Client).unwrap();
    assert_eq!(target.platform(), "windows");
    assert_eq!(target.texture_format(), TextureFormatOverride::Bc);
    assert_eq!(
        ImportTarget::standard("steamos", ImportRole::Client)
            .unwrap()
            .platform(),
        "steamos"
    );
    assert_eq!(
        ImportTarget::standard("fedora", ImportRole::Client)
            .unwrap()
            .platform(),
        "fedora"
    );
    assert_eq!(
        ImportTarget::standard("ubuntu", ImportRole::Client)
            .unwrap()
            .platform(),
        "ubuntu"
    );
}

#[test]
fn mobile_platform_produces_exact_target() {
    let target = ImportTarget::standard("android", ImportRole::Client).unwrap();
    assert_eq!(target.platform(), "android");
    assert_eq!(target.texture_format(), TextureFormatOverride::Astc);
}

#[test]
fn web_platform_produces_exact_target() {
    let target = ImportTarget::standard("web", ImportRole::Client).unwrap();
    assert_eq!(target.platform(), "web");
    assert_eq!(target.texture_format(), TextureFormatOverride::Original);
}
