use std::collections::{BTreeSet, HashSet};

pub const REQUIRED_ENGINE_PACKAGE: &str = "acacia-core";
pub const EDITOR_CORE_PACKAGE: &str = "acacia-editor";
pub const PLATFORM_BUILD_PACKAGE: &str = "acacia-platform-build";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnginePackageKind {
    Required,
    Optional,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnginePackageDomain {
    Core,
    Editor,
    Feature,
    BuildFoundation,
    Platform,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EnginePackageSpec {
    pub id: &'static str,
    pub display_name: &'static str,
    pub description: &'static str,
    pub kind: EnginePackageKind,
    pub domain: EnginePackageDomain,
    pub requires: &'static [&'static str],
    pub runtime_features: &'static [&'static str],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatformBuildTargetSpec {
    pub token: &'static str,
    pub label: &'static str,
    pub package_id: &'static str,
    pub first_target: bool,
    pub run_supported: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ResolvedEnginePackages {
    requested: Vec<String>,
    enabled: Vec<String>,
}

impl ResolvedEnginePackages {
    pub fn requested(&self) -> &[String] {
        &self.requested
    }

    pub fn enabled(&self) -> &[String] {
        &self.enabled
    }

    pub fn contains(&self, id: &str) -> bool {
        self.enabled.iter().any(|enabled| enabled == id)
    }
}

pub fn managed_engine_package_defines(packages: &ResolvedEnginePackages) -> String {
    std::iter::once("ACACIA_ENGINE_PACKAGE_FILTERED".to_string())
        .chain(
            packages
                .enabled()
                .iter()
                .map(|package| managed_engine_package_define(package)),
        )
        .collect::<Vec<_>>()
        .join(";")
}

pub fn managed_engine_package_define(package: &str) -> String {
    let mut define = String::from("ACACIA_ENGINE_PACKAGE_");
    for ch in package.chars() {
        if ch.is_ascii_alphanumeric() {
            define.push(ch.to_ascii_uppercase());
        } else {
            define.push('_');
        }
    }
    define
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EnginePackageError {
    #[error("unknown engine package '{0}'")]
    Unknown(String),

    #[error("duplicate engine package '{0}'")]
    Duplicate(String),

    #[error("required engine package '{0}' must not be listed in [engine.packages].enabled")]
    RequiredListed(String),

    #[error("engine package dependency cycle at '{0}'")]
    Cycle(String),
}

pub static CATALOG: &[EnginePackageSpec] = &[
    EnginePackageSpec {
        id: REQUIRED_ENGINE_PACKAGE,
        display_name: "Acacia Core",
        description: "General nodes, assets, serialization, scripting lifecycle, time, and debug services.",
        kind: EnginePackageKind::Required,
        domain: EnginePackageDomain::Core,
        requires: &[],
        runtime_features: &["acacia-core"],
    },
    EnginePackageSpec {
        id: EDITOR_CORE_PACKAGE,
        display_name: "Acacia Editor",
        description: "Editor shell, inspector, hierarchy, viewport, asset browser, and editor plugin host.",
        kind: EnginePackageKind::Required,
        domain: EnginePackageDomain::Editor,
        requires: &[REQUIRED_ENGINE_PACKAGE],
        runtime_features: &[],
    },
    EnginePackageSpec {
        id: "acacia-input",
        display_name: "Input",
        description: "Keyboard, mouse, pointer, touch, and gamepad input.",
        kind: EnginePackageKind::Optional,
        domain: EnginePackageDomain::Feature,
        requires: &[REQUIRED_ENGINE_PACKAGE],
        runtime_features: &["acacia-input"],
    },
    EnginePackageSpec {
        id: "acacia-render",
        display_name: "Rendering",
        description: "Shared renderer, viewport authoring view modes, render graph, GPU resources, meshes, materials, and images.",
        kind: EnginePackageKind::Optional,
        domain: EnginePackageDomain::Feature,
        requires: &[REQUIRED_ENGINE_PACKAGE],
        runtime_features: &["acacia-render"],
    },
    EnginePackageSpec {
        id: "acacia-render2d",
        display_name: "2D Rendering",
        description: "2D renderer, sprites, tilemaps, Camera2D, 2D materials, and 2D lighting.",
        kind: EnginePackageKind::Optional,
        domain: EnginePackageDomain::Feature,
        requires: &["acacia-render"],
        runtime_features: &["acacia-render2d"],
    },
    EnginePackageSpec {
        id: "acacia-render3d",
        display_name: "3D Rendering",
        description: "3D renderer, meshes, materials, lights, Camera3D, sky, and post effects.",
        kind: EnginePackageKind::Optional,
        domain: EnginePackageDomain::Feature,
        requires: &["acacia-render"],
        runtime_features: &["acacia-render3d"],
    },
    EnginePackageSpec {
        id: "acacia-terrain",
        display_name: "Terrain",
        description: "3D terrain components, terrain data, terrain tile streaming, CPU sampling, and terrain render features.",
        kind: EnginePackageKind::Optional,
        domain: EnginePackageDomain::Feature,
        requires: &["acacia-render3d"],
        runtime_features: &["acacia-terrain"],
    },
    EnginePackageSpec {
        id: "acacia-ui",
        display_name: "UI",
        description: "General-node UI documents, HTML/CSS layout, painting, and UI input routing.",
        kind: EnginePackageKind::Optional,
        domain: EnginePackageDomain::Feature,
        requires: &["acacia-input", "acacia-render"],
        runtime_features: &["acacia-ui"],
    },
    EnginePackageSpec {
        id: "acacia-audio",
        display_name: "Audio",
        description: "Audio clips, sources, listeners, mixer routing, and 2D/3D spatial audio.",
        kind: EnginePackageKind::Optional,
        domain: EnginePackageDomain::Feature,
        requires: &[REQUIRED_ENGINE_PACKAGE],
        runtime_features: &["acacia-audio"],
    },
    EnginePackageSpec {
        id: "acacia-video",
        display_name: "Video",
        description: "Video assets, playback components, video textures, UI output, world output, and audio routing.",
        kind: EnginePackageKind::Optional,
        domain: EnginePackageDomain::Feature,
        requires: &["acacia-ui", "acacia-audio"],
        runtime_features: &["acacia-video"],
    },
    EnginePackageSpec {
        id: "acacia-physics2d",
        display_name: "2D Physics",
        description: "2D colliders, rigid bodies, triggers, raycasts, queries, contacts, and joints.",
        kind: EnginePackageKind::Optional,
        domain: EnginePackageDomain::Feature,
        requires: &[REQUIRED_ENGINE_PACKAGE],
        runtime_features: &["acacia-physics2d"],
    },
    EnginePackageSpec {
        id: "acacia-physics3d",
        display_name: "3D Physics",
        description: "3D colliders, rigid bodies, triggers, raycasts, queries, contacts, and joints.",
        kind: EnginePackageKind::Optional,
        domain: EnginePackageDomain::Feature,
        requires: &[REQUIRED_ENGINE_PACKAGE],
        runtime_features: &["acacia-physics3d"],
    },
    EnginePackageSpec {
        id: "acacia-cloth",
        display_name: "Cloth",
        description: "3D cloth simulation, cloth mesh output, and cloth FFI editing APIs.",
        kind: EnginePackageKind::Optional,
        domain: EnginePackageDomain::Feature,
        requires: &["acacia-render3d", "acacia-physics3d"],
        runtime_features: &["acacia-cloth"],
    },
    EnginePackageSpec {
        id: "acacia-animation",
        display_name: "Animation",
        description: "Animation clips, curves, animation playback, and animated property binding.",
        kind: EnginePackageKind::Optional,
        domain: EnginePackageDomain::Feature,
        requires: &[REQUIRED_ENGINE_PACKAGE],
        runtime_features: &["acacia-animation"],
    },
    EnginePackageSpec {
        id: "acacia-timeline",
        display_name: "Timeline",
        description: "Timeline assets, tracks, clips, director runtime sequencing, and timeline editor windows.",
        kind: EnginePackageKind::Optional,
        domain: EnginePackageDomain::Feature,
        requires: &["acacia-animation", "acacia-audio"],
        runtime_features: &["acacia-timeline"],
    },
    EnginePackageSpec {
        id: "acacia-camera",
        display_name: "Camera",
        description: "Virtual cameras, follow cameras, camera rigs, blends, priorities, and constraints.",
        kind: EnginePackageKind::Optional,
        domain: EnginePackageDomain::Feature,
        requires: &[REQUIRED_ENGINE_PACKAGE],
        runtime_features: &["acacia-camera"],
    },
    EnginePackageSpec {
        id: "acacia-navigation2d",
        display_name: "2D Navigation",
        description: "2D navmesh/grid navigation, agents, obstacles, and path queries.",
        kind: EnginePackageKind::Optional,
        domain: EnginePackageDomain::Feature,
        requires: &[REQUIRED_ENGINE_PACKAGE],
        runtime_features: &["acacia-navigation2d"],
    },
    EnginePackageSpec {
        id: "acacia-navigation3d",
        display_name: "3D Navigation",
        description: "3D navmesh navigation, agents, obstacles, and path queries.",
        kind: EnginePackageKind::Optional,
        domain: EnginePackageDomain::Feature,
        requires: &[REQUIRED_ENGINE_PACKAGE],
        runtime_features: &["acacia-navigation3d"],
    },
    EnginePackageSpec {
        id: "acacia-net",
        display_name: "Networking",
        description: "Sessions, transports, replication-facing APIs, and network diagnostics.",
        kind: EnginePackageKind::Optional,
        domain: EnginePackageDomain::Feature,
        requires: &[REQUIRED_ENGINE_PACKAGE],
        runtime_features: &["acacia-net"],
    },
    EnginePackageSpec {
        id: "acacia-storage",
        display_name: "Storage",
        description: "Save/load, persistence policies, save slots, and project/user data paths.",
        kind: EnginePackageKind::Optional,
        domain: EnginePackageDomain::Feature,
        requires: &[REQUIRED_ENGINE_PACKAGE],
        runtime_features: &["acacia-storage"],
    },
    EnginePackageSpec {
        id: "acacia-behavior",
        display_name: "Behavior",
        description: "Behavior graph assets, behavior runners, leaf binding, and behavior authoring metadata.",
        kind: EnginePackageKind::Optional,
        domain: EnginePackageDomain::Feature,
        requires: &[REQUIRED_ENGINE_PACKAGE],
        runtime_features: &["acacia-behavior"],
    },
    EnginePackageSpec {
        id: "acacia-collections",
        display_name: "Collections",
        description: "Spatial collections, bounded containers, collection FFI handles, and native query helpers.",
        kind: EnginePackageKind::Optional,
        domain: EnginePackageDomain::Feature,
        requires: &[REQUIRED_ENGINE_PACKAGE],
        runtime_features: &["acacia-collections"],
    },
    EnginePackageSpec {
        id: "acacia-particles2d",
        display_name: "2D Particles",
        description: "2D particle emitters, shapes, materials, and simulation.",
        kind: EnginePackageKind::Optional,
        domain: EnginePackageDomain::Feature,
        requires: &["acacia-render2d"],
        runtime_features: &["acacia-particles2d"],
    },
    EnginePackageSpec {
        id: "acacia-particles3d",
        display_name: "3D Particles",
        description: "3D particle emitters, shapes, materials, and simulation.",
        kind: EnginePackageKind::Optional,
        domain: EnginePackageDomain::Feature,
        requires: &["acacia-render3d"],
        runtime_features: &["acacia-particles3d"],
    },
    EnginePackageSpec {
        id: PLATFORM_BUILD_PACKAGE,
        display_name: "Platform Build",
        description: "Shared build/export pipeline, artifact staging, diagnostics, and platform target registry.",
        kind: EnginePackageKind::Optional,
        domain: EnginePackageDomain::BuildFoundation,
        requires: &[REQUIRED_ENGINE_PACKAGE],
        runtime_features: &[],
    },
    EnginePackageSpec {
        id: "acacia-platform-macos",
        display_name: "macOS Platform",
        description: "macOS app bundle export, runtime collection, plist/icon hooks, and local signing hooks.",
        kind: EnginePackageKind::Optional,
        domain: EnginePackageDomain::Platform,
        requires: &[PLATFORM_BUILD_PACKAGE],
        runtime_features: &[],
    },
    EnginePackageSpec {
        id: "acacia-platform-steamos",
        display_name: "SteamOS Platform",
        description: "SteamOS export profile, Steam Deck/controller defaults, and Linux runtime dependency validation.",
        kind: EnginePackageKind::Optional,
        domain: EnginePackageDomain::Platform,
        requires: &[PLATFORM_BUILD_PACKAGE],
        runtime_features: &[],
    },
    EnginePackageSpec {
        id: "acacia-platform-fedora",
        display_name: "Fedora Platform",
        description: "Fedora desktop export profile and runtime dependency validation.",
        kind: EnginePackageKind::Optional,
        domain: EnginePackageDomain::Platform,
        requires: &[PLATFORM_BUILD_PACKAGE],
        runtime_features: &[],
    },
    EnginePackageSpec {
        id: "acacia-platform-ubuntu",
        display_name: "Ubuntu Platform",
        description: "Ubuntu desktop export profile and runtime dependency validation.",
        kind: EnginePackageKind::Optional,
        domain: EnginePackageDomain::Platform,
        requires: &[PLATFORM_BUILD_PACKAGE],
        runtime_features: &[],
    },
    EnginePackageSpec {
        id: "acacia-platform-windows",
        display_name: "Windows Platform",
        description: "Windows desktop export profile and runtime dependency validation.",
        kind: EnginePackageKind::Optional,
        domain: EnginePackageDomain::Platform,
        requires: &[PLATFORM_BUILD_PACKAGE],
        runtime_features: &[],
    },
    EnginePackageSpec {
        id: "acacia-platform-linux",
        display_name: "General Linux Platform",
        description: "Generic Linux desktop export profile and runtime dependency validation.",
        kind: EnginePackageKind::Optional,
        domain: EnginePackageDomain::Platform,
        requires: &[PLATFORM_BUILD_PACKAGE],
        runtime_features: &[],
    },
    EnginePackageSpec {
        id: "acacia-platform-android",
        display_name: "Android Platform",
        description: "Android export profile, NDK toolchain probes, and APK/AAB staging.",
        kind: EnginePackageKind::Optional,
        domain: EnginePackageDomain::Platform,
        requires: &[PLATFORM_BUILD_PACKAGE],
        runtime_features: &[],
    },
    EnginePackageSpec {
        id: "acacia-platform-ios",
        display_name: "iOS Platform",
        description: "iOS device export profile, Xcode toolchain probes, and app bundle staging.",
        kind: EnginePackageKind::Optional,
        domain: EnginePackageDomain::Platform,
        requires: &[PLATFORM_BUILD_PACKAGE],
        runtime_features: &[],
    },
    EnginePackageSpec {
        id: "acacia-platform-ios-sim",
        display_name: "iOS Simulator Platform",
        description: "iOS Simulator export profile, Xcode toolchain probes, and simulator bundle staging.",
        kind: EnginePackageKind::Optional,
        domain: EnginePackageDomain::Platform,
        requires: &[PLATFORM_BUILD_PACKAGE],
        runtime_features: &[],
    },
];

pub static DEFAULT_3D_PACKAGES: &[&str] = &[
    "acacia-input",
    "acacia-render3d",
    "acacia-ui",
    "acacia-physics3d",
    "acacia-audio",
    "acacia-animation",
    "acacia-camera",
    "acacia-storage",
    PLATFORM_BUILD_PACKAGE,
    "acacia-platform-macos",
];

pub static GAME_2D_PACKAGES: &[&str] = &[
    "acacia-input",
    "acacia-render2d",
    "acacia-ui",
    "acacia-physics2d",
    "acacia-audio",
    "acacia-animation",
    "acacia-camera",
    "acacia-navigation2d",
    "acacia-storage",
    PLATFORM_BUILD_PACKAGE,
    "acacia-platform-macos",
];

pub static PLATFORM_BUILD_TARGETS: &[PlatformBuildTargetSpec] = &[
    PlatformBuildTargetSpec {
        token: "macos",
        label: "macOS",
        package_id: "acacia-platform-macos",
        first_target: true,
        run_supported: false,
    },
    PlatformBuildTargetSpec {
        token: "steamos",
        label: "SteamOS",
        package_id: "acacia-platform-steamos",
        first_target: true,
        run_supported: false,
    },
    PlatformBuildTargetSpec {
        token: "fedora",
        label: "Fedora",
        package_id: "acacia-platform-fedora",
        first_target: true,
        run_supported: false,
    },
    PlatformBuildTargetSpec {
        token: "ubuntu",
        label: "Ubuntu",
        package_id: "acacia-platform-ubuntu",
        first_target: true,
        run_supported: false,
    },
    PlatformBuildTargetSpec {
        token: "windows",
        label: "Windows",
        package_id: "acacia-platform-windows",
        first_target: false,
        run_supported: false,
    },
    PlatformBuildTargetSpec {
        token: "linux",
        label: "General Linux",
        package_id: "acacia-platform-linux",
        first_target: false,
        run_supported: false,
    },
    PlatformBuildTargetSpec {
        token: "android",
        label: "Android",
        package_id: "acacia-platform-android",
        first_target: false,
        run_supported: true,
    },
    PlatformBuildTargetSpec {
        token: "ios",
        label: "iOS",
        package_id: "acacia-platform-ios",
        first_target: false,
        run_supported: false,
    },
    PlatformBuildTargetSpec {
        token: "ios-sim",
        label: "iOS Simulator",
        package_id: "acacia-platform-ios-sim",
        first_target: false,
        run_supported: false,
    },
];

pub fn catalog() -> &'static [EnginePackageSpec] {
    CATALOG
}

pub fn package_spec(id: &str) -> Option<&'static EnginePackageSpec> {
    CATALOG.iter().find(|spec| spec.id == id)
}

pub fn runtime_cargo_features_for_package(id: &str) -> &'static [&'static str] {
    package_spec(id)
        .map(|spec| spec.runtime_features)
        .unwrap_or(&[])
}

pub fn platform_build_targets() -> &'static [PlatformBuildTargetSpec] {
    PLATFORM_BUILD_TARGETS
}

pub fn platform_build_target(token: &str) -> Option<&'static PlatformBuildTargetSpec> {
    PLATFORM_BUILD_TARGETS
        .iter()
        .find(|target| target.token == token)
}

pub fn enabled_platform_build_targets(
    packages: &ResolvedEnginePackages,
) -> Vec<&'static PlatformBuildTargetSpec> {
    if !packages.contains(PLATFORM_BUILD_PACKAGE) {
        return Vec::new();
    }
    PLATFORM_BUILD_TARGETS
        .iter()
        .filter(|target| packages.contains(target.package_id))
        .collect()
}

pub fn resolve_engine_packages<I, S>(
    enabled: I,
) -> Result<ResolvedEnginePackages, EnginePackageError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut requested = Vec::new();
    let mut seen_requested = HashSet::new();
    for id in enabled {
        let id = id.as_ref().trim();
        if id.is_empty() {
            continue;
        }
        let Some(spec) = package_spec(id) else {
            return Err(EnginePackageError::Unknown(id.to_string()));
        };
        if spec.kind == EnginePackageKind::Required {
            return Err(EnginePackageError::RequiredListed(id.to_string()));
        }
        if !seen_requested.insert(id.to_string()) {
            return Err(EnginePackageError::Duplicate(id.to_string()));
        }
        requested.push(id.to_string());
    }

    let mut enabled_set = BTreeSet::new();
    enable_package(REQUIRED_ENGINE_PACKAGE, &mut enabled_set, &mut Vec::new())?;
    enable_package(EDITOR_CORE_PACKAGE, &mut enabled_set, &mut Vec::new())?;
    for id in &requested {
        enable_package(id, &mut enabled_set, &mut Vec::new())?;
    }

    Ok(ResolvedEnginePackages {
        requested,
        enabled: enabled_set.into_iter().collect(),
    })
}

fn enable_package(
    id: &str,
    enabled: &mut BTreeSet<String>,
    stack: &mut Vec<String>,
) -> Result<(), EnginePackageError> {
    let Some(spec) = package_spec(id) else {
        return Err(EnginePackageError::Unknown(id.to_string()));
    };
    if stack.iter().any(|entry| entry == id) {
        return Err(EnginePackageError::Cycle(id.to_string()));
    }
    if enabled.contains(id) {
        return Ok(());
    }
    stack.push(id.to_string());
    for dep in spec.requires {
        enable_package(dep, enabled, stack)?;
    }
    stack.pop();
    enabled.insert(spec.id.to_string());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_required_core_editor_and_transitive_dependencies() {
        let resolved = resolve_engine_packages(["acacia-ui"]).unwrap();
        assert!(resolved.contains("acacia-core"));
        assert!(resolved.contains("acacia-editor"));
        assert!(resolved.contains("acacia-ui"));
        assert!(resolved.contains("acacia-input"));
        assert!(resolved.contains("acacia-render"));
        assert!(!resolved.contains("acacia-render2d"));
        assert!(!resolved.contains("acacia-render3d"));
    }

    #[test]
    fn rejects_unknown_package_ids() {
        let err = resolve_engine_packages(["does-not-exist"]).unwrap_err();
        assert_eq!(
            err,
            EnginePackageError::Unknown("does-not-exist".to_string())
        );
    }

    #[test]
    fn rejects_duplicate_requested_packages() {
        let err = resolve_engine_packages(["acacia-ui", "acacia-ui"]).unwrap_err();
        assert_eq!(err, EnginePackageError::Duplicate("acacia-ui".to_string()));
    }

    #[test]
    fn rejects_required_package_in_enabled_list() {
        let err = resolve_engine_packages(["acacia-core"]).unwrap_err();
        assert_eq!(
            err,
            EnginePackageError::RequiredListed("acacia-core".to_string())
        );
        let err = resolve_engine_packages(["acacia-editor"]).unwrap_err();
        assert_eq!(
            err,
            EnginePackageError::RequiredListed("acacia-editor".to_string())
        );
    }

    #[test]
    fn ui_is_general_and_does_not_require_2d_or_3d_rendering() {
        let spec = package_spec("acacia-ui").unwrap();
        assert!(!spec.requires.contains(&"acacia-render2d"));
        assert!(!spec.requires.contains(&"acacia-render3d"));
    }

    #[test]
    fn default_presets_do_not_list_required_packages() {
        assert!(!DEFAULT_3D_PACKAGES.contains(&REQUIRED_ENGINE_PACKAGE));
        assert!(!DEFAULT_3D_PACKAGES.contains(&EDITOR_CORE_PACKAGE));
        assert!(!GAME_2D_PACKAGES.contains(&REQUIRED_ENGINE_PACKAGE));
        assert!(!GAME_2D_PACKAGES.contains(&EDITOR_CORE_PACKAGE));
        resolve_engine_packages(DEFAULT_3D_PACKAGES.iter().copied()).unwrap();
        resolve_engine_packages(GAME_2D_PACKAGES.iter().copied()).unwrap();
    }

    #[test]
    fn render2d_package_owns_tilemap_and_lighting_runtime() {
        let resolved = resolve_engine_packages(["acacia-render2d"]).unwrap();
        assert!(resolved.contains("acacia-render"));
        assert!(resolved.contains("acacia-render2d"));

        let shared_features = runtime_cargo_features_for_package("acacia-render");
        assert!(shared_features.contains(&"acacia-render"));
        let features = runtime_cargo_features_for_package("acacia-render2d");
        assert_eq!(features, ["acacia-render2d"]);
    }

    #[test]
    fn render3d_package_depends_on_shared_rendering() {
        let resolved = resolve_engine_packages(["acacia-render3d"]).unwrap();
        assert!(resolved.contains("acacia-render"));
        assert!(resolved.contains("acacia-render3d"));
        assert!(runtime_cargo_features_for_package("acacia-render").contains(&"acacia-render"));
        assert!(runtime_cargo_features_for_package("acacia-render3d").contains(&"acacia-render3d"));
    }

    #[test]
    fn terrain_is_its_own_3d_render_package() {
        let resolved = resolve_engine_packages(["acacia-terrain"]).unwrap();
        assert!(resolved.contains("acacia-render"));
        assert!(resolved.contains("acacia-render3d"));
        assert!(resolved.contains("acacia-terrain"));
        let features = runtime_cargo_features_for_package("acacia-terrain");
        assert_eq!(features, ["acacia-terrain"]);
    }

    #[test]
    fn cloth_is_its_own_3d_package() {
        let resolved = resolve_engine_packages(["acacia-cloth"]).unwrap();
        assert!(resolved.contains("acacia-render3d"));
        assert!(resolved.contains("acacia-physics3d"));
        assert!(resolved.contains("acacia-cloth"));
        assert!(runtime_cargo_features_for_package("acacia-cloth").contains(&"acacia-cloth"));
    }

    #[test]
    fn behavior_and_collections_are_explicit_feature_packages() {
        let resolved = resolve_engine_packages(["acacia-behavior", "acacia-collections"]).unwrap();
        assert!(resolved.contains("acacia-behavior"));
        assert!(resolved.contains("acacia-collections"));
        assert!(runtime_cargo_features_for_package("acacia-behavior").contains(&"acacia-behavior"));
        assert!(runtime_cargo_features_for_package("acacia-collections")
            .contains(&"acacia-collections"));
    }

    #[test]
    fn timeline_includes_audio_track_dependency() {
        let resolved = resolve_engine_packages(["acacia-timeline"]).unwrap();
        assert!(resolved.contains("acacia-animation"));
        assert!(resolved.contains("acacia-audio"));
        assert!(resolved.contains("acacia-timeline"));
    }

    #[test]
    fn platform_build_package_registers_no_target_by_itself() {
        let resolved = resolve_engine_packages([PLATFORM_BUILD_PACKAGE]).unwrap();
        assert!(resolved.contains(PLATFORM_BUILD_PACKAGE));
        assert!(enabled_platform_build_targets(&resolved).is_empty());
    }

    #[test]
    fn platform_targets_are_package_filtered() {
        let resolved = resolve_engine_packages(["acacia-platform-macos"]).unwrap();
        let targets = enabled_platform_build_targets(&resolved);
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0].token, "macos");
        assert_eq!(targets[0].package_id, "acacia-platform-macos");
        assert!(resolved.contains(PLATFORM_BUILD_PACKAGE));
        assert!(!targets.iter().any(|target| target.token == "linux"));
    }

    #[test]
    fn managed_defines_cover_transitive_enabled_packages() {
        let resolved = resolve_engine_packages(["acacia-ui", "acacia-render2d"]).unwrap();
        let defines = managed_engine_package_defines(&resolved);
        assert!(defines.contains("ACACIA_ENGINE_PACKAGE_FILTERED"));
        assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_CORE"));
        assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_EDITOR"));
        assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_INPUT"));
        assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_RENDER"));
        assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_RENDER2D"));
        assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_UI"));
        assert_eq!(
            managed_engine_package_define("acacia-particles2d"),
            "ACACIA_ENGINE_PACKAGE_ACACIA_PARTICLES2D"
        );
    }
}
