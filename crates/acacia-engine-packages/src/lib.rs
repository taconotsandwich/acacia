use std::collections::{BTreeSet, HashSet};

pub const REQUIRED_ENGINE_PACKAGE: &str = "engine";
pub const EDITOR_CORE_PACKAGE: &str = "editor-core";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnginePackageKind {
    Required,
    Optional,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EnginePackageSpec {
    pub id: &'static str,
    pub display_name: &'static str,
    pub description: &'static str,
    pub kind: EnginePackageKind,
    pub requires: &'static [&'static str],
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
        display_name: "Engine Core",
        description: "General nodes, components, assets, scripting lifecycle, time, and debug services.",
        kind: EnginePackageKind::Required,
        requires: &[],
    },
    EnginePackageSpec {
        id: "window",
        display_name: "Window",
        description: "Window creation, surface sizing, and platform frame integration.",
        kind: EnginePackageKind::Optional,
        requires: &[REQUIRED_ENGINE_PACKAGE],
    },
    EnginePackageSpec {
        id: "input",
        display_name: "Input",
        description: "Keyboard, pointer, and gamepad input.",
        kind: EnginePackageKind::Optional,
        requires: &["window"],
    },
    EnginePackageSpec {
        id: "core-2d",
        display_name: "2D Core",
        description: "2D nodes, transforms, cameras, and bounds.",
        kind: EnginePackageKind::Optional,
        requires: &[REQUIRED_ENGINE_PACKAGE],
    },
    EnginePackageSpec {
        id: "core-3d",
        display_name: "3D Core",
        description: "3D nodes, transforms, cameras, and bounds.",
        kind: EnginePackageKind::Optional,
        requires: &[REQUIRED_ENGINE_PACKAGE],
    },
    EnginePackageSpec {
        id: "rendering",
        display_name: "Rendering",
        description: "Shared render graph, materials, meshes, images, GPU, and render targets.",
        kind: EnginePackageKind::Optional,
        requires: &["window"],
    },
    EnginePackageSpec {
        id: "rendering-2d",
        display_name: "2D Rendering",
        description: "Sprites, 2D camera output, 2D sorting, and 2D render pipelines.",
        kind: EnginePackageKind::Optional,
        requires: &["rendering", "core-2d"],
    },
    EnginePackageSpec {
        id: "rendering-3d",
        display_name: "3D Rendering",
        description: "3D camera output, mesh rendering, 3D lights, sky, post effects, and 3D render pipelines.",
        kind: EnginePackageKind::Optional,
        requires: &["rendering", "core-3d"],
    },
    EnginePackageSpec {
        id: "ui",
        display_name: "UI",
        description: "General-node UI documents, layout, style, painting, and UI input routing.",
        kind: EnginePackageKind::Optional,
        requires: &["rendering", "input", "window"],
    },
    EnginePackageSpec {
        id: "physics",
        display_name: "Physics",
        description: "Shared physics scheduling and collision data.",
        kind: EnginePackageKind::Optional,
        requires: &[REQUIRED_ENGINE_PACKAGE],
    },
    EnginePackageSpec {
        id: "physics-2d",
        display_name: "2D Physics",
        description: "2D rigid bodies, colliders, sensors, joints, and queries.",
        kind: EnginePackageKind::Optional,
        requires: &["physics", "core-2d"],
    },
    EnginePackageSpec {
        id: "physics-3d",
        display_name: "3D Physics",
        description: "3D rigid bodies, colliders, sensors, joints, and queries.",
        kind: EnginePackageKind::Optional,
        requires: &["physics", "core-3d"],
    },
    EnginePackageSpec {
        id: "audio",
        display_name: "Audio",
        description: "Audio buses, sources, listeners, and runtime mixing.",
        kind: EnginePackageKind::Optional,
        requires: &[REQUIRED_ENGINE_PACKAGE],
    },
    EnginePackageSpec {
        id: "audio-2d",
        display_name: "2D Audio",
        description: "2D spatial audio authoring and routing.",
        kind: EnginePackageKind::Optional,
        requires: &["audio", "core-2d"],
    },
    EnginePackageSpec {
        id: "audio-3d",
        display_name: "3D Audio",
        description: "3D spatial audio authoring and routing.",
        kind: EnginePackageKind::Optional,
        requires: &["audio", "core-3d"],
    },
    EnginePackageSpec {
        id: "animation",
        display_name: "Animation",
        description: "Animation clips, timelines, tracks, curves, and playback.",
        kind: EnginePackageKind::Optional,
        requires: &[REQUIRED_ENGINE_PACKAGE],
    },
    EnginePackageSpec {
        id: "animation-2d",
        display_name: "2D Animation",
        description: "2D animation bindings and authoring helpers.",
        kind: EnginePackageKind::Optional,
        requires: &["animation", "rendering-2d"],
    },
    EnginePackageSpec {
        id: "animation-3d",
        display_name: "3D Animation",
        description: "3D animation bindings and authoring helpers.",
        kind: EnginePackageKind::Optional,
        requires: &["animation", "core-3d"],
    },
    EnginePackageSpec {
        id: "tweening",
        display_name: "Tweening",
        description: "Tween tracks and runtime interpolation helpers.",
        kind: EnginePackageKind::Optional,
        requires: &[REQUIRED_ENGINE_PACKAGE],
    },
    EnginePackageSpec {
        id: "cinemachine",
        display_name: "Camera Motion",
        description: "Camera controller foundations.",
        kind: EnginePackageKind::Optional,
        requires: &[REQUIRED_ENGINE_PACKAGE],
    },
    EnginePackageSpec {
        id: "cinemachine-2d",
        display_name: "2D Camera Motion",
        description: "2D camera follow and framing controllers.",
        kind: EnginePackageKind::Optional,
        requires: &["cinemachine", "core-2d"],
    },
    EnginePackageSpec {
        id: "cinemachine-3d",
        display_name: "3D Camera Motion",
        description: "3D camera follow and framing controllers.",
        kind: EnginePackageKind::Optional,
        requires: &["cinemachine", "core-3d"],
    },
    EnginePackageSpec {
        id: "tilemap",
        display_name: "Tilemap",
        description: "Tilemap nodes, chunks, colliders, and rendering.",
        kind: EnginePackageKind::Optional,
        requires: &["rendering-2d"],
    },
    EnginePackageSpec {
        id: "lighting-2d",
        display_name: "2D Lighting",
        description: "2D lights, shadows, ambient light, and light-aware 2D render passes.",
        kind: EnginePackageKind::Optional,
        requires: &["rendering-2d"],
    },
    EnginePackageSpec {
        id: "navigation",
        display_name: "Navigation",
        description: "Navigation surfaces, agents, and path queries.",
        kind: EnginePackageKind::Optional,
        requires: &[REQUIRED_ENGINE_PACKAGE],
    },
    EnginePackageSpec {
        id: "navigation-2d",
        display_name: "2D Navigation",
        description: "2D navigation surfaces, agents, and path queries.",
        kind: EnginePackageKind::Optional,
        requires: &["navigation", "core-2d"],
    },
    EnginePackageSpec {
        id: "navigation-3d",
        display_name: "3D Navigation",
        description: "3D navigation surfaces, agents, and path queries.",
        kind: EnginePackageKind::Optional,
        requires: &["navigation", "core-3d"],
    },
    EnginePackageSpec {
        id: "terrain",
        display_name: "Terrain",
        description: "Terrain data, import, and runtime terrain components.",
        kind: EnginePackageKind::Optional,
        requires: &[REQUIRED_ENGINE_PACKAGE],
    },
    EnginePackageSpec {
        id: "terrain-2d",
        display_name: "2D Terrain",
        description: "2D terrain data and authoring.",
        kind: EnginePackageKind::Optional,
        requires: &["terrain", "core-2d"],
    },
    EnginePackageSpec {
        id: "terrain-3d",
        display_name: "3D Terrain",
        description: "3D terrain components, editing, and rendering.",
        kind: EnginePackageKind::Optional,
        requires: &["terrain", "core-3d", "rendering-3d"],
    },
    EnginePackageSpec {
        id: "vfx",
        display_name: "VFX",
        description: "Visual effects authoring, simulation, and rendering foundations.",
        kind: EnginePackageKind::Optional,
        requires: &["rendering"],
    },
    EnginePackageSpec {
        id: "vfx-2d",
        display_name: "2D VFX",
        description: "2D visual effects bindings and render passes.",
        kind: EnginePackageKind::Optional,
        requires: &["vfx", "rendering-2d"],
    },
    EnginePackageSpec {
        id: "vfx-3d",
        display_name: "3D VFX",
        description: "3D visual effects bindings and render passes.",
        kind: EnginePackageKind::Optional,
        requires: &["vfx", "rendering-3d"],
    },
    EnginePackageSpec {
        id: "video",
        display_name: "Video",
        description: "Video playback through UI, world components, audio, and cutscene output.",
        kind: EnginePackageKind::Optional,
        requires: &["rendering", "ui", "audio"],
    },
    EnginePackageSpec {
        id: "persistence",
        display_name: "Persistence",
        description: "Save slots, persistence policies, and project data storage.",
        kind: EnginePackageKind::Optional,
        requires: &[REQUIRED_ENGINE_PACKAGE],
    },
    EnginePackageSpec {
        id: "behavior",
        display_name: "Behavior",
        description: "Behavior-tree and gameplay behavior authoring.",
        kind: EnginePackageKind::Optional,
        requires: &[REQUIRED_ENGINE_PACKAGE],
    },
    EnginePackageSpec {
        id: "collections",
        display_name: "Collections",
        description: "Collection assets and collection runtime helpers.",
        kind: EnginePackageKind::Optional,
        requires: &[REQUIRED_ENGINE_PACKAGE],
    },
    EnginePackageSpec {
        id: "networking",
        display_name: "Networking",
        description: "Client/server transport, sessions, and networked gameplay helpers.",
        kind: EnginePackageKind::Optional,
        requires: &[REQUIRED_ENGINE_PACKAGE],
    },
    EnginePackageSpec {
        id: "cloth",
        display_name: "Cloth",
        description: "Cloth simulation components and authoring.",
        kind: EnginePackageKind::Optional,
        requires: &["physics-3d"],
    },
];

pub static DEFAULT_3D_PACKAGES: &[&str] = &[
    "window",
    "input",
    "core-3d",
    "rendering-3d",
    "ui",
    "physics-3d",
    "audio-3d",
    "animation-3d",
    "tweening",
    "terrain-3d",
    "vfx-3d",
    "persistence",
];

pub static GAME_2D_PACKAGES: &[&str] = &[
    "window",
    "input",
    "core-2d",
    "rendering-2d",
    "ui",
    "physics-2d",
    "audio-2d",
    "animation-2d",
    "tweening",
    "tilemap",
    "persistence",
];

pub fn catalog() -> &'static [EnginePackageSpec] {
    CATALOG
}

pub fn package_spec(id: &str) -> Option<&'static EnginePackageSpec> {
    CATALOG.iter().find(|spec| spec.id == id)
}

pub fn cargo_feature_for_package(id: &str) -> String {
    format!("engine-package-{id}")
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
    fn resolves_required_engine_and_transitive_dependencies() {
        let resolved = resolve_engine_packages(["ui"]).unwrap();
        assert!(resolved.contains("engine"));
        assert!(resolved.contains("ui"));
        assert!(resolved.contains("rendering"));
        assert!(resolved.contains("input"));
        assert!(resolved.contains("window"));
        assert!(!resolved.contains("rendering-2d"));
        assert!(!resolved.contains("rendering-3d"));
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
        let err = resolve_engine_packages(["ui", "ui"]).unwrap_err();
        assert_eq!(err, EnginePackageError::Duplicate("ui".to_string()));
    }

    #[test]
    fn rejects_required_package_in_enabled_list() {
        let err = resolve_engine_packages(["engine"]).unwrap_err();
        assert_eq!(
            err,
            EnginePackageError::RequiredListed("engine".to_string())
        );
    }

    #[test]
    fn ui_is_general_and_does_not_require_2d_or_3d() {
        let spec = package_spec("ui").unwrap();
        assert!(!spec.requires.contains(&"core-2d"));
        assert!(!spec.requires.contains(&"core-3d"));
        assert!(!spec.requires.contains(&"rendering-2d"));
        assert!(!spec.requires.contains(&"rendering-3d"));
    }

    #[test]
    fn default_presets_do_not_list_required_engine() {
        assert!(!DEFAULT_3D_PACKAGES.contains(&REQUIRED_ENGINE_PACKAGE));
        assert!(!GAME_2D_PACKAGES.contains(&REQUIRED_ENGINE_PACKAGE));
        resolve_engine_packages(DEFAULT_3D_PACKAGES.iter().copied()).unwrap();
        resolve_engine_packages(GAME_2D_PACKAGES.iter().copied()).unwrap();
    }

    #[test]
    fn game_2d_preset_keeps_lighting_explicit() {
        assert!(GAME_2D_PACKAGES.contains(&"rendering-2d"));
        assert!(!GAME_2D_PACKAGES.contains(&"lighting-2d"));
        let resolved = resolve_engine_packages(GAME_2D_PACKAGES.iter().copied()).unwrap();
        assert!(!resolved.contains("lighting-2d"));
    }
}
