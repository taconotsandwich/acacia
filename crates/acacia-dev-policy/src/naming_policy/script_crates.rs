//! Script-facing Rust crates whose public APIs participate in the Rust <-> C#
//! twin check.
//!
//! Each entry maps a Rust workspace package to the C# assembly that carries its
//! twins, the portable feature set needed to expose its full script-facing API
//! (without host-only OS/audio backends), and the reason it is script-facing.

/// One script-facing Rust crate entry.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ScriptFacingCrate {
    /// Cargo package name.
    pub package: &'static str,
    /// Target C# assembly (`Acacia.Engine`, `Acacia.Editor`, `Acacia.Testing`).
    pub target_assembly: &'static str,
    /// Comma-separated Cargo features enabled when running `cargo-public-api`.
    pub features: &'static str,
    /// Short rationale for inclusion.
    pub reason: &'static str,
}

/// Proposed set of script-facing Rust crates:
///
/// - Engine game scripting (`Acacia.Engine`): the domain crates re-exported by
///   the `acacia` facade (excluding OS/physics backend crates `acacia-winit`,
///   `acacia-physics2d-rapier`, and `acacia-physics3d-rapier`), plus
///   `acacia-script-rs`, `acacia-tree`, and `acacia-zone`.
/// - Editor plugin scripting (`Acacia.Editor`): `acacia-editor-rs`.
/// - Project test scripting (`Acacia.Testing`): `acacia-test`.
pub const SCRIPT_FACING_CRATES: &[ScriptFacingCrate] = &[
    // --- Acacia.Engine: core scripting & data ---
    ScriptFacingCrate {
        package: "acacia-script-rs",
        target_assembly: "Acacia.Engine",
        features: "std,plugin,ui,profiler,replication,assets,node-components,dimension-2d,dimension-3d",
        reason: "Rust game scripting lifecycle, ScriptCtx, attributes, persistence/UI/behavior facades",
    },
    ScriptFacingCrate {
        package: "acacia-core",
        target_assembly: "Acacia.Engine",
        features: "std",
        reason: "Core math bounds, colors, AssetId, LayerMask, and pose value types",
    },
    ScriptFacingCrate {
        package: "acacia-value",
        target_assembly: "Acacia.Engine",
        features: "std",
        reason: "Dynamic value types shared by curves, zones, and authored data",
    },
    ScriptFacingCrate {
        package: "acacia-curve",
        target_assembly: "Acacia.Engine",
        features: "std",
        reason: "Curve, CurveKey, Ease, and curve interpolation API",
    },
    ScriptFacingCrate {
        package: "acacia-ecs",
        target_assembly: "Acacia.Engine",
        features: "std,dimension-2d,dimension-3d",
        reason: "Entity, Transform2D/3D, WorldTransform2D/3D, hierarchy, and ECS access",
    },
    ScriptFacingCrate {
        package: "acacia-app",
        target_assembly: "Acacia.Engine",
        features: "std,console,dimension-2d,dimension-3d",
        reason: "Time, clocks, layer/tag/collision settings, and application configuration types",
    },
    ScriptFacingCrate {
        package: "acacia-asset",
        target_assembly: "Acacia.Engine",
        features: "std",
        reason: "Asset metadata and asset path/handle types",
    },
    ScriptFacingCrate {
        package: "acacia-loader",
        target_assembly: "Acacia.Engine",
        features: "std",
        reason: "AssetServer, asset loading state, and loader traits",
    },
    ScriptFacingCrate {
        package: "acacia-node",
        target_assembly: "Acacia.Engine",
        features: "std,console,dimension-2d,dimension-3d,managed-scripting,scripting",
        reason: "Node components, hierarchy names, and component descriptors",
    },
    ScriptFacingCrate {
        package: "acacia-tree",
        target_assembly: "Acacia.Engine",
        features: "std",
        reason: "Value-tree serialization (TreeReader, TreeWriter, LoadMode, Upgradable)",
    },
    ScriptFacingCrate {
        package: "acacia-zone",
        target_assembly: "Acacia.Engine",
        features: "dimension-2d,dimension-3d",
        reason: "Zone2D/3D, Zones, ZoneProfile, and zone query API",
    },
    ScriptFacingCrate {
        package: "acacia-profiler",
        target_assembly: "Acacia.Engine",
        features: "",
        reason: "Profiler and ProfilerScope instrumentation API",
    },
    // --- Acacia.Engine: input, window, graphics & rendering ---
    ScriptFacingCrate {
        package: "acacia-input",
        target_assembly: "Acacia.Engine",
        features: "action-maps",
        reason: "Keyboard, mouse, touch, gamepad, and input action map API",
    },
    ScriptFacingCrate {
        package: "acacia-window",
        target_assembly: "Acacia.Engine",
        features: "",
        reason: "Window, cursor, monitor, and display mode API",
    },
    ScriptFacingCrate {
        package: "acacia-gizmos",
        target_assembly: "Acacia.Engine",
        features: "dimension-2d,dimension-3d",
        reason: "Gizmos2D/3D and GizmoAsset2D/3D debug drawing API",
    },
    ScriptFacingCrate {
        package: "acacia-gpu",
        target_assembly: "Acacia.Engine",
        features: "compute",
        reason: "RuntimeTexture, RenderTexture, ComputeBuffer, ComputeShader, and readback API",
    },
    ScriptFacingCrate {
        package: "acacia-image",
        target_assembly: "Acacia.Engine",
        features: "",
        reason: "Texture asset and ImageFormat types",
    },
    ScriptFacingCrate {
        package: "acacia-shader",
        target_assembly: "Acacia.Engine",
        features: "",
        reason: "Shader asset and shader library types",
    },
    ScriptFacingCrate {
        package: "acacia-render",
        target_assembly: "Acacia.Engine",
        features: "",
        reason: "Shared camera, render layer mask, and rendering configuration types",
    },
    ScriptFacingCrate {
        package: "acacia-render2d",
        target_assembly: "Acacia.Engine",
        features: "render,lighting-2d",
        reason: "Camera2D, SpriteRenderer, Sprite, and 2D rendering components",
    },
    ScriptFacingCrate {
        package: "acacia-render3d",
        target_assembly: "Acacia.Engine",
        features: "",
        reason: "Camera3D, MeshRenderer, MeshFilter, SkinnedMeshRenderer, and 3D rendering",
    },
    ScriptFacingCrate {
        package: "acacia-light2d",
        target_assembly: "Acacia.Engine",
        features: "",
        reason: "2D lights and shadow casters",
    },
    ScriptFacingCrate {
        package: "acacia-light3d",
        target_assembly: "Acacia.Engine",
        features: "",
        reason: "DirectionalLight3D, PointLight3D, SpotLight, and AmbientLight",
    },
    ScriptFacingCrate {
        package: "acacia-line",
        target_assembly: "Acacia.Engine",
        features: "",
        reason: "LineRenderer and TrailRenderer components",
    },
    ScriptFacingCrate {
        package: "acacia-material",
        target_assembly: "Acacia.Engine",
        features: "",
        reason: "Material and material property API",
    },
    ScriptFacingCrate {
        package: "acacia-mesh",
        target_assembly: "Acacia.Engine",
        features: "",
        reason: "Mesh, MeshBuilder, and vertex layout API",
    },
    ScriptFacingCrate {
        package: "acacia-post",
        target_assembly: "Acacia.Engine",
        features: "post3d",
        reason: "Post-processing volumes and effects",
    },
    ScriptFacingCrate {
        package: "acacia-environment",
        target_assembly: "Acacia.Engine",
        features: "runtime,runtime-render",
        reason: "Atmosphere, sky, fog, and environment components",
    },
    ScriptFacingCrate {
        package: "acacia-water",
        target_assembly: "Acacia.Engine",
        features: "runtime-render,physics-3d",
        reason: "Water surface and buoyancy components",
    },
    ScriptFacingCrate {
        package: "acacia-cloth",
        target_assembly: "Acacia.Engine",
        features: "runtime,runtime-render",
        reason: "Cloth simulation components",
    },
    // --- Acacia.Engine: gameplay, physics, animation, audio, UI, net ---
    ScriptFacingCrate {
        package: "acacia-animation2d",
        target_assembly: "Acacia.Engine",
        features: "render",
        reason: "2D sprite animation clips and Animator2D",
    },
    ScriptFacingCrate {
        package: "acacia-animation3d",
        target_assembly: "Acacia.Engine",
        features: "runtime,runtime-render,physics",
        reason: "3D Animator3D, AnimationClip, AnimationGraph, Skeleton, and Montage API",
    },
    ScriptFacingCrate {
        package: "acacia-audio-core",
        target_assembly: "Acacia.Engine",
        features: "",
        reason: "Audio core handle, id, and bus types re-exported by acacia-audio",
    },
    ScriptFacingCrate {
        package: "acacia-audio-device",
        target_assembly: "Acacia.Engine",
        features: "script-bridge",
        reason: "Audio device playback, placement, and voice API re-exported by acacia-audio",
    },
    ScriptFacingCrate {
        package: "acacia-audio-effects",
        target_assembly: "Acacia.Engine",
        features: "convolution",
        reason: "Audio effects and presets re-exported by acacia-audio",
    },
    ScriptFacingCrate {
        package: "acacia-audio-event",
        target_assembly: "Acacia.Engine",
        features: "dimension-2d,dimension-3d,analysis,convolution,hrtf,script-bridge",
        reason: "Audio events, sources, and listener components re-exported by acacia-audio",
    },
    ScriptFacingCrate {
        package: "acacia-audio-event-model",
        target_assembly: "Acacia.Engine",
        features: "convolution",
        reason: "Audio event model descriptors re-exported by acacia-audio",
    },
    ScriptFacingCrate {
        package: "acacia-audio-mixer",
        target_assembly: "Acacia.Engine",
        features: "",
        reason: "Audio mixer buses, snapshots, and VCAs re-exported by acacia-audio",
    },
    ScriptFacingCrate {
        package: "acacia-audio-mixer-control",
        target_assembly: "Acacia.Engine",
        features: "",
        reason: "Audio mixer control commands re-exported by acacia-audio",
    },
    ScriptFacingCrate {
        package: "acacia-audio-spatial",
        target_assembly: "Acacia.Engine",
        features: "",
        reason: "Audio spatialization and attenuation settings re-exported by acacia-audio",
    },
    ScriptFacingCrate {
        package: "acacia-audio-voice",
        target_assembly: "Acacia.Engine",
        features: "convolution",
        reason: "Audio voice controls and parameters re-exported by acacia-audio",
    },
    ScriptFacingCrate {
        package: "acacia-audio-midi",
        target_assembly: "Acacia.Engine",
        features: "",
        reason: "MIDI playback and synthesis types re-exported by acacia-audio",
    },
    ScriptFacingCrate {
        package: "acacia-audio-bank",
        target_assembly: "Acacia.Engine",
        features: "",
        reason: "Audio bank loading and inspection types re-exported by acacia-audio",
    },
    ScriptFacingCrate {
        package: "acacia-audio-analysis",
        target_assembly: "Acacia.Engine",
        features: "analysis",
        reason: "Audio spectrum, loudness, and envelope analysis re-exported by acacia-audio",
    },
    ScriptFacingCrate {
        package: "acacia-audio-clock",
        target_assembly: "Acacia.Engine",
        features: "",
        reason: "Audio musical clock and sync types re-exported by acacia-audio",
    },
    ScriptFacingCrate {
        package: "acacia-audio-source-graph",
        target_assembly: "Acacia.Engine",
        features: "convolution",
        reason: "Audio source graph types re-exported by acacia-audio",
    },
    ScriptFacingCrate {
        package: "acacia-behavior",
        target_assembly: "Acacia.Engine",
        features: "",
        reason: "Behavior tree runtime, tasks, and blackboard API",
    },
    ScriptFacingCrate {
        package: "acacia-collections",
        target_assembly: "Acacia.Engine",
        features: "",
        reason: "SpatialMap, RingBuffer, and gameplay collections",
    },
    ScriptFacingCrate {
        package: "acacia-graph-view-ui",
        target_assembly: "Acacia.Engine",
        features: "",
        reason: "Gameplay-visible graph view UI component",
    },
    ScriptFacingCrate {
        package: "acacia-http-server",
        target_assembly: "Acacia.Engine",
        features: "",
        reason: "Embedded HttpServer, routes, requests, and responses",
    },
    ScriptFacingCrate {
        package: "acacia-navigation",
        target_assembly: "Acacia.Engine",
        features: "",
        reason: "Shared navigation mesh statistics and agent state types",
    },
    ScriptFacingCrate {
        package: "acacia-navigation2d",
        target_assembly: "Acacia.Engine",
        features: "physics-2d",
        reason: "NavMesh2D and NavMeshAgent2D API",
    },
    ScriptFacingCrate {
        package: "acacia-navigation3d",
        target_assembly: "Acacia.Engine",
        features: "",
        reason: "NavMesh3D and NavMeshAgent3D API",
    },
    ScriptFacingCrate {
        package: "acacia-net",
        target_assembly: "Acacia.Engine",
        features: "dimension-2d,dimension-3d,native-script-replication,script-bridge",
        reason: "Multiplayer client/server, connections, RPC, and replication API",
    },
    ScriptFacingCrate {
        package: "acacia-vfx",
        target_assembly: "Acacia.Engine",
        features: "",
        reason: "Shared particle effect, parameters, and emitter control types",
    },
    ScriptFacingCrate {
        package: "acacia-particles2d",
        target_assembly: "Acacia.Engine",
        features: "physics-2d",
        reason: "2D particle systems, emit params, and events",
    },
    ScriptFacingCrate {
        package: "acacia-particles3d",
        target_assembly: "Acacia.Engine",
        features: "physics-3d",
        reason: "3D particle systems, emit params, and events",
    },
    ScriptFacingCrate {
        package: "acacia-physics2d",
        target_assembly: "Acacia.Engine",
        features: "",
        reason: "2D physics world, rigidbodies, colliders, joints, and character controllers",
    },
    ScriptFacingCrate {
        package: "acacia-physics3d",
        target_assembly: "Acacia.Engine",
        features: "",
        reason: "3D physics world, rigidbodies, colliders, joints, and character controllers",
    },
    ScriptFacingCrate {
        package: "acacia-storage",
        target_assembly: "Acacia.Engine",
        features: "",
        reason: "SaveSystem, save slots, and Options persistence API",
    },
    ScriptFacingCrate {
        package: "acacia-terrain",
        target_assembly: "Acacia.Engine",
        features: "terrain2d,terrain3d,dimension-2d,dimension-3d,render-2d,render-3d,physics-2d,physics-3d",
        reason: "Terrain2D, Terrain3D, and terrain tile data API",
    },
    ScriptFacingCrate {
        package: "acacia-tilemap",
        target_assembly: "Acacia.Engine",
        features: "tilemap2d,tilemap3d,dimension-3d,render,render-3d,physics-2d,physics-3d,navigation-2d,navigation-3d",
        reason: "Tilemap2D, Tilemap3D, TileData2D/3D, and Tileset2D/3D API",
    },
    ScriptFacingCrate {
        package: "acacia-tween",
        target_assembly: "Acacia.Engine",
        features: "dimension-2d,dimension-3d,camera-2d,camera-3d,material,audio,ui",
        reason: "Tween and sequence animation API",
    },
    ScriptFacingCrate {
        package: "acacia-ui-api",
        target_assembly: "Acacia.Engine",
        features: "",
        reason: "UI element ids, events, actions, values, and pointer types re-exported by acacia-ui",
    },
    ScriptFacingCrate {
        package: "acacia-ui-core",
        target_assembly: "Acacia.Engine",
        features: "",
        reason: "UI document, stylesheet, and DOM types re-exported by acacia-ui",
    },
    ScriptFacingCrate {
        package: "acacia-ui-mount",
        target_assembly: "Acacia.Engine",
        features: "",
        reason: "UI canvas, mount, screen stack, popups, and presentation types re-exported by acacia-ui",
    },
    ScriptFacingCrate {
        package: "acacia-ui-script",
        target_assembly: "Acacia.Engine",
        features: "",
        reason: "UI script presentation commands and listeners re-exported by acacia-ui/acacia-script-rs",
    },
    ScriptFacingCrate {
        package: "acacia-ui-style",
        target_assembly: "Acacia.Engine",
        features: "",
        reason: "UI styling, media environment, and color scheme types re-exported by acacia-ui",
    },
    ScriptFacingCrate {
        package: "acacia-ui-input",
        target_assembly: "Acacia.Engine",
        features: "",
        reason: "UI pointer capture and on-screen keyboard types re-exported by acacia-ui",
    },
    ScriptFacingCrate {
        package: "acacia-video",
        target_assembly: "Acacia.Engine",
        features: "ui",
        reason: "VideoPlayer, VideoClip, and VideoEvent API",
    },
    // --- Acacia.Editor: editor plugin scripting ---
    ScriptFacingCrate {
        package: "acacia-editor-rs",
        target_assembly: "Acacia.Editor",
        features: "plugin,graph",
        reason: "Rust editor plugin API (twin of Acacia.Editor)",
    },
    // --- Acacia.Testing: project test scripting ---
    ScriptFacingCrate {
        package: "acacia-test",
        target_assembly: "Acacia.Testing",
        features: "native",
        reason: "Rust project testing API (twin of Acacia.Testing)",
    },
];
