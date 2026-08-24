use acacia_project::manifest::{BuildHostKind, BuildHostProfile, HostSelection};

use super::*;

#[test]
fn fixed_platforms_resolve_their_pinned_triple() {
    let profile = BuildHostProfile {
        kind: BuildHostKind::NoStd,
        target: Some("riscv64gc-unknown-none-elf".to_string()),
        heap_bytes: None,
    };
    let selection = HostSelection::Profile("firmware", &profile);
    for platform in [
        TargetPlatform::Windows,
        TargetPlatform::Linux,
        TargetPlatform::SteamOS,
        TargetPlatform::Fedora,
        TargetPlatform::Ubuntu,
        TargetPlatform::MacOS,
        TargetPlatform::Android,
        TargetPlatform::Ios,
        TargetPlatform::IosSimulator,
        TargetPlatform::Web,
    ] {
        let resolved = ResolvedBuildTarget::resolve(platform, &selection).unwrap();
        assert_eq!(resolved.platform, platform);
        assert_eq!(resolved.triple, platform.fixed_rust_target().unwrap());
        assert_eq!(
            resolved.architecture,
            platform.fixed_architecture().unwrap()
        );
    }
}

#[test]
fn bare_requires_the_manifest_triple() {
    let error = ResolvedBuildTarget::resolve(TargetPlatform::Bare, &HostSelection::Std)
        .unwrap_err()
        .to_string();
    assert_eq!(
        error,
        "target 'bare' requires a [build.host.<name>] profile with target = \"<bare triple>\" (for example \"aarch64-unknown-none\"), selected with --host or [build.host] default"
    );
}

#[test]
fn bare_rejects_non_none_os_triples() {
    let profile = BuildHostProfile {
        kind: BuildHostKind::NoStd,
        target: Some("aarch64-unknown-linux-gnu".to_string()),
        heap_bytes: None,
    };
    let selection = HostSelection::Profile("handheld", &profile);
    let error = ResolvedBuildTarget::resolve(TargetPlatform::Bare, &selection)
        .unwrap_err()
        .to_string();
    assert_eq!(
        error,
        "[build.host.handheld].target \"aarch64-unknown-linux-gnu\" is not a bare-metal triple (expected an OS component of \"none\", like \"aarch64-unknown-none\")"
    );
}

#[test]
fn bare_accepts_common_bare_metal_triples() {
    for triple in [
        "aarch64-unknown-none",
        "thumbv7em-none-eabihf",
        "riscv64gc-unknown-none-elf",
    ] {
        let profile = BuildHostProfile {
            kind: BuildHostKind::NoStd,
            target: Some(triple.to_string()),
            heap_bytes: None,
        };
        let selection = HostSelection::Profile("firmware", &profile);
        let resolved = ResolvedBuildTarget::resolve(TargetPlatform::Bare, &selection).unwrap();
        assert_eq!(resolved.triple, triple);
        assert_eq!(resolved.architecture, triple.split('-').next().unwrap());
    }
}
