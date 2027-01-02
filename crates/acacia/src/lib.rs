#![forbid(unsafe_code)]
#![cfg_attr(not(feature = "std"), no_std)]
#![warn(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    clippy::alloc_instead_of_core
)]

//! Acacia engine facade: the one engine crate a game's Rust scripts and native
//! plugins name. Audio processor plugins are the one exception: they name the
//! dependency-free C ABI crate `acacia-audio-plugin-api` instead. Each module
//! is made of engine crates' `script` modules, the script API those crates
//! declare. The core tier modules (`app`, `ecs`, `loader`, `node`, `plugin`) and
//! `script` are one crate's `script` module each; `core` lists the items of
//! `acacia-core`'s and `acacia-tree`'s, and `curves` those of `acacia-curve`'s
//! and `acacia-spline`'s, which C# keeps in one namespace each. Every other
//! module is one `Acacia.Engine` namespace: a crate's whole `script` module when
//! it holds that namespace alone, or the items of several crates' `script` modules that C# keeps in the namespace,
//! listed by name. `editor` is the API of importer plugins, its
//! `Acacia.Editor.Assets` namespace; the editor itself is extended in C# alone.
//! `script`, behind the feature of that name, is the API every script is
//! written against. A crate that leaves the feature off links no script API
//! and loads as a library. The feature lattice is generated from the
//! engine-package catalog; every package feature name is an engine package id,
//! the same vocabulary a C# game names in `<name>.acaprj`.

extern crate alloc;

pub use acacia_dylib::script as plugin;
pub use acacia_loader::script as loader;
pub use acacia_node::script as node;
/// `Acacia.Testing`: the project test SDK `#[acacia_test]` cases are written
/// against, which `acacia test` runs in a host, and `ScriptHarness`, the world
/// a plain `cargo test` attaches scripts to and drives. A game turns
/// `test-harness` on in its `[dev-dependencies]` and its `acacia-tests`
/// feature alone, so no player build carries it.
#[cfg(feature = "test-harness")]
pub use acacia_test::script as testing;

/// `Acacia.Engine`: the clock, launch values, tag settings and the events of the
/// application's life.
pub mod app {
    pub use acacia_app::script::{
        AppExit, ApplicationFocusEvent, ApplicationLowMemoryEvent, ApplicationQuitEvent, ApplicationSuspendEvent,
        ClockError, ClockState, FrameRenderMode, FrameUpdateMode, LaunchValueError, LaunchValues, TagSettings, Time,
    };
}

/// `Acacia.Engine`: tags, transforms and what a component type declares.
pub mod ecs {
    pub use acacia_ecs::script::{
        ActivityPolicy, Component, ComponentClone, EnableableComponent, MapEntities, TagError, TagId, TagMatch,
        TagQuery, TagQueryMode, TagRegistry, Tags,
    };
    #[cfg(feature = "dimension-2d")]
    pub use acacia_ecs::script::{Transform2D, WorldTransform2D};
    #[cfg(feature = "dimension-3d")]
    pub use acacia_ecs::script::{Transform3D, WorldTransform3D};
}

/// The API every script is written against: its macros, callbacks, context and
/// the handles the context gives.
#[cfg(feature = "script")]
pub mod script {
    pub use acacia_script_rs::script::{
        Application, ApplicationError, AssetError, AssetGroupHandle, AssetHandle, AssetLoadError, Assets, Awake,
        Behavior, BehaviorInput, BehaviorStep, DataError, Debug, EventStream, Events, FixedUpdate, InspectorAttribute,
        InstantiateError, LateUpdate, NodeId, NodeIdParseError, NodePath, NodePathError, OnApplicationFocusGained,
        OnApplicationFocusLost, OnApplicationQuit, OnApplicationResumed, OnApplicationSuspended, OnDestroy, OnDisable,
        OnEnable, OnLowMemory, OpenUrlError, Profiler, ProfilerScope, ProjectSettings, ProjectSettingsType,
        ReparentMode, ResourceSet, ScriptCtx, SpawnError, SpawnOptions, SpawnPlacement, Start, TeleportError, Update,
        Wait, World, data, inspector_attribute, options, project_settings, script, script_methods, serializable,
    };
}

/// `Acacia.Engine`: the values, handles and serialization hooks C# keeps in its root
/// namespace.
pub mod core {
    pub use acacia_core::script::{
        Asset, AssetId, AssetIdParseError, AssetRef, AssetState, ClockId, ClockIdError, Entity, NodePose2D, NodePose3D,
        Resource, SettingBlend, SettingBlock, SettingEnumValue, SettingError, SettingErrorCode, SettingField,
        SettingOverride, SettingRange, SettingSchema, SettingValue, SettingValueKind, Task, Uuid,
    };
    pub use acacia_tree::script::{SerializationCallbacks, StoredFields, TreeError, Upgradable};
}

/// `Acacia.Engine.Curves`: easing, keyed curves, the float curve asset and
/// splines.
pub mod curves {
    pub use acacia_curve::script::{
        Curve, CurveError, CurveExtrapolation, CurveInterpolation, CurveKey, CurveKeyIter, Ease, EaseDirection,
        FloatCurve, StepPosition,
    };
    pub use acacia_spline::script::{
        Spline2D, Spline3D, SplineData, SplineError, SplineNearest2D, SplineNearest3D, SplinePoint2D, SplinePoint3D,
        SplineTangentMode,
    };
}

/// What the engine's macros expand through in a game, which names no engine
/// crate but this one. Not an API: its paths change with the macros.
#[doc(hidden)]
pub mod __private {
    #[cfg(all(feature = "acacia-behavior", feature = "script"))]
    pub use acacia_behavior::__private as behavior;
    #[cfg(feature = "acacia-input")]
    pub use acacia_input::__private as input;
    #[cfg(feature = "acacia-networking")]
    pub use acacia_net::__private as net;
    #[cfg(feature = "script")]
    pub use acacia_script_rs::__private as script;
    #[cfg(feature = "test-harness")]
    pub use acacia_test::__private as testing;
    #[cfg(feature = "std")]
    pub use acacia_zone::__private as zone;
}

/// `Acacia.Engine.Mathematics`: the vectors, quaternion and matrices, the
/// scalar helpers, bounds, shapes, rays and their intersection tests, colors,
/// [`SeededRandom`] and [`Noise`].
pub mod mathematics {
    pub use acacia_core::script::{
        Aabb3D, BVec2, BVec3, BoundsInt, Capsule, Circle, Color, Color32, Frustum, Geometry2D, Geometry3D, Matrix3x2,
        Matrix4x4, Noise, OrientedBox, Plane, Quaternion, RangeInt, Ray, Ray2D, Rect, RectInt, SeededRandom, Sphere,
        Triangle, Vector2, Vector2Int, Vector3, Vector3Int, Vector4, approximately, delta_angle, inverse_lerp, lerp,
        lerp_angle, lerp_unclamped, move_towards, move_towards_angle, ping_pong, remap, repeat, smooth_damp,
        smooth_step,
    };
}

/// `Acacia.Engine.Animation`: the playback handles, graph parameter and slot
/// handles, tag events, checkpoints, bone masks, root motion and ragdoll types
/// the 2D and 3D animation packages share.
#[cfg(any(feature = "acacia-animation2d", feature = "acacia-animation3d"))]
pub mod animation {
    pub use acacia_animation_core::script::{
        AnimationBool, AnimationCheckpoint, AnimationCheckpointError, AnimationFade, AnimationFloat, AnimationInt,
        AnimationLodMode, AnimationNodeId, AnimationParameterId, AnimationPlayError, AnimationRestart,
        AnimationSeekEvents, AnimationSlot, AnimationSlotId, AnimationState, AnimationSync, AnimationTag,
        AnimationTagEvent, AnimationTrigger, AnimationUpdateMode, BoneIndex, BoneMask, GraphInstanceError,
        MontageSection, MontageSectionError, ParameterLayout, RagdollPhase, RootMotionMode, SlotReplacement,
        TagEventType,
    };
    #[cfg(any(feature = "acacia-physics2d", feature = "acacia-physics3d"))]
    pub use acacia_animation_core::script::{RagdollState, RagdollTransitionError};
    pub use acacia_core::script::{
        PlaybackContribution, PlaybackHandle, PlaybackOwner, PlaybackResult, PlaybackStatus, PlaybackStop,
    };
}
#[cfg(feature = "acacia-animation2d")]
pub use acacia_animation2d::script as animation2d;
/// `Acacia.Engine.Animation3D`: 3D animators, their graphs, clips and montages,
/// and the data that fits them to a skeleton.
#[cfg(feature = "acacia-animation3d")]
pub mod animation3d {
    pub use acacia_animation3d::script::{
        AnimationClip3D, AnimationGraph3D, AnimationVector3, Animator3D, ChainIKSolver, MirrorMapping, Montage3D,
        MorphTargetData, MotionDatabase, RetargetMap, Skeleton3D, Skin3D,
    };
}
#[cfg(feature = "acacia-audio")]
pub use acacia_audio::script as audio;
#[cfg(feature = "acacia-behavior")]
pub use acacia_behavior::script as behavior;
#[cfg(feature = "acacia-cloth")]
pub use acacia_cloth_runtime::script as cloth;
#[cfg(feature = "acacia-collections")]
pub use acacia_collections::script as collections;

/// `Acacia.Engine.Compute`: compute shaders, their kernel and input
/// handles, compute buffers and asynchronous GPU readback.
#[cfg(feature = "acacia-compute")]
pub mod compute {
    pub use acacia_compute::script::{
        AsyncGpuReadback, ComputeBuffer, ComputeBufferError, ComputeShader, ComputeShaderError,
    };
    pub use acacia_gpu::script::{ComputeInput, ComputeKernel, GpuReadbackRequest};
}

#[cfg(feature = "acacia-environment3d")]
pub use acacia_environment::script as environments;
#[cfg(feature = "acacia-rendering")]
pub use acacia_gizmos::script as gizmos;
#[cfg(feature = "acacia-input")]
pub use acacia_input::script as input;
#[cfg(feature = "acacia-lighting2d")]
pub use acacia_light2d::script as lighting2d;
#[cfg(feature = "acacia-rendering3d")]
pub use acacia_light3d::script as lighting3d;
#[cfg(feature = "acacia-navigation")]
pub use acacia_navigation::script as navigation;
#[cfg(feature = "acacia-navigation2d")]
pub use acacia_navigation2d::script as navigation2d;
#[cfg(feature = "acacia-navigation3d")]
pub use acacia_navigation3d::script as navigation3d;
#[cfg(feature = "acacia-networking")]
pub use acacia_net::script as networking;
#[cfg(feature = "acacia-particles2d")]
pub use acacia_particles2d::script as particles2d;
#[cfg(feature = "acacia-particles3d")]
pub use acacia_particles3d::script as particles3d;

/// `Acacia.Engine.Physics`: the body types, contact combining and collision
/// layers the 2D and 3D physics packages share.
#[cfg(any(feature = "acacia-physics2d", feature = "acacia-physics3d"))]
pub mod physics {
    pub use acacia_app::script::CollisionSettings;
    pub use acacia_core::script::{BodyType, CombineMode, PhysicsEventPhase};
    pub use acacia_ecs::script::{CollisionFilter, PhysicsLayerMask, PhysicsLayerNames};
    pub use acacia_physics_core::script::{
        CharacterControllerError, ColliderError, JointError, JointMotor, PhysicsError, RigidbodyError,
    };
}
#[cfg(feature = "acacia-physics2d")]
pub use acacia_physics2d::script as physics2d;
#[cfg(feature = "acacia-physics3d")]
pub use acacia_physics3d::script as physics3d;

/// `Acacia.Engine.Post`: post-processing overrides and modes.
#[cfg(feature = "acacia-post")]
pub mod post {
    pub use acacia_post::script::{
        AntiAliasing, AntiAliasingMode, BloomOverride, ColorGradingMode, ColorGradingOverride, TonemapOverride,
    };
    #[cfg(feature = "acacia-rendering3d")]
    pub use acacia_post::script::{DepthOfFieldOverride, MotionBlurOverride};
}

/// `Acacia.Engine.Rendering`: cameras' clear and viewport settings, textures,
/// color space, render layer masks, the render and sort layer settings, the
/// sort layer and order every renderer that sorts draws by, and the color
/// vision filter.
#[cfg(feature = "acacia-rendering")]
pub mod rendering {
    pub use acacia_app::script::{ColorSpace, RenderLayerMask, RenderLayerSettings, SortLayer, SortOrder};
    pub use acacia_core::script::{FilterMode, TextureKind, TextureRef, TextureWrapMode};
    pub use acacia_gpu::script::{ReadbackError, RuntimeRenderTextureError, RuntimeTextureError, TextureFormat};
    pub use acacia_image::script::Texture;
    pub use acacia_render::script::{
        AcaciaRenderCamera, AcaciaRenderFeature, AcaciaRenderPipeline, AcaciaRenderPipelineFrame, AcaciaRenderer2D,
        AcaciaRenderer3D, BlitDesc, BlurDesc, CameraClearMode, CameraRef, CameraRenderOverrides, CameraSourceKind,
        CameraViewport, ClearDesc, ColorVision, ColorVisionDeficiency, ColorVisionError, ColorVisionMode,
        ComputeDispatchDesc, ComputePassBuilder, CullingParams, CullingResults, DrawMeshDesc, GraphBufferDesc,
        GraphBufferHandle, GraphTextureDesc, GraphTextureHandle, GraphTextureSize, Graphics, GraphicsDeviceLimits,
        GraphicsError, MaterialInstance, MaterialPassTag, MsaaSampleCount, PrimitiveTopology, RasterPassBuilder,
        RenderGraph, RenderGraphContext, RenderGraphError, RenderPassEvent, RenderPipelineEvent,
        RenderPipelineEventKind, RenderPipelineEvents, RenderSortCriteria, RenderStateBlock, RenderTexture,
        RendererListDesc, RenderingPaths, ScreenSize, SortLayerSettings, TargetTextureError, TextRenderer,
        TextRendererError,
    };
    pub use acacia_rendering_script::script::{
        CameraRefScriptExt, GraphicsScriptExt, RenderGraphScriptExt, RenderTextureDescriptor, RuntimeRenderTexture,
        RuntimeTexture, ScreenCapture, ScreenCaptureRequest,
    };
    pub use acacia_shader::script::Shader;
    pub use acacia_text::script::{Font, GlyphRasterMode};
}
/// `Acacia.Engine.Rendering2D`: 2D cameras, sprites, atlases, sorting groups,
/// sprite masks and parallax layers.
#[cfg(feature = "acacia-rendering2d")]
pub mod rendering2d {
    pub use acacia_render2d::script::{
        Camera2D, Camera2DError, ParallaxLayer, ParallaxLayerError, PivotMode, PixelFramingMode, PixelScalingMode,
        PixelSnapMode, PixelUpscaleFilter, PixelsPerUnit, SortingGroup, Sprite, SpriteDrawMode, SpriteMask,
        SpriteMaskError, SpriteMaskInteraction, SpriteRenderer, SpriteRendererError, TextureAtlas,
    };
    pub use acacia_rendering2d_script::script::Camera2DScriptExt;
}

/// `Acacia.Engine.Rendering3D`: 3D cameras, materials, meshes, lines and
/// trails, decals, skinning and the 3D render settings.
#[cfg(feature = "acacia-rendering3d")]
pub mod rendering3d {
    #[cfg(feature = "acacia-animation3d")]
    pub use acacia_animation3d::script::BlendShapeError;
    #[cfg(all(feature = "acacia-animation3d", feature = "script"))]
    pub use acacia_animation3d::script::BlendShapes;
    pub use acacia_core::script::{
        MeshKind, MeshRef, ShadowCastingMode, SkinInfluence, SkinInfluences, SkinInfluencesError,
    };
    pub use acacia_line::script::{LineAlignment, LineRenderer, LineRendererError, TextureMode, TrailRenderer};
    pub use acacia_material::script::{ContactShadowOverride, DiffusionProfile};
    pub use acacia_mesh::script::Mesh;
    pub use acacia_post::script::TemporalAntiAliasingQuality;
    pub use acacia_render::script::{CameraRenderType, EnvironmentEffects, ExposureMode, Material, RenderingPath};
    pub use acacia_render3d::script::{
        BillboardRenderer, BillboardRendererError, Camera3D, Camera3DError, CameraLens, CloudQuality, Decal,
        DecalChannels, ExposureMetering, ExposureOverride, ExposureSettings, GlobalIllumination, InstanceSpace,
        InstancedMeshError, InstancedMeshRenderer, MaterialOverrideError, MaterialOverrides, MaterialPropertyKey,
        MeshData, MeshFilter, MeshRenderer, ProjectionType, RuntimeMesh, RuntimeMeshError, SkinnedMeshRenderer,
        SkyEnvironmentUpdate, lit_material_keys, pbr_material_keys, stylized_material_keys, unlit_material_keys,
    };
}

/// `Acacia.Engine.Persistence`: save slots and options.
#[cfg(feature = "acacia-persistence")]
pub mod persistence {
    pub use acacia_core::script::{
        AutoSaveConfig, OptionsChangedHandle, PersistenceError, SaveMetadata, SaveReadResult, SaveSlotInfo,
        SaveStorageAvailability, SaveStorageStatus, SaveTask, SaveThumbnail,
    };
    #[cfg(feature = "script")]
    pub use acacia_script_rs::script::{Options, OptionsType, SaveSystem};
}
#[cfg(feature = "acacia-terrain3d")]
pub use acacia_terrain_runtime::script as terrain3d;
#[cfg(feature = "acacia-terrain2d")]
pub use acacia_terrain2d::script as terrain2d;
#[cfg(feature = "acacia-tilemap")]
pub use acacia_tilemap::script as tilemap2d;
#[cfg(any(feature = "acacia-tilemap", feature = "acacia-tilemap3d"))]
pub use acacia_tilemap_core::script as tilemap;
#[cfg(feature = "acacia-tilemap3d")]
pub use acacia_tilemap3d::script as tilemap3d;
#[cfg(feature = "acacia-tweening")]
pub use acacia_tween::script as tweening;
#[cfg(feature = "acacia-ui")]
pub use acacia_ui::script as ui;
#[cfg(any(feature = "acacia-particles2d", feature = "acacia-particles3d"))]
pub use acacia_vfx::script as particles;
#[cfg(feature = "acacia-video")]
pub use acacia_video::script as video;
#[cfg(feature = "acacia-water")]
pub use acacia_water::script as water;

/// `Acacia.Engine.Window`: windows, their modes, the cursor lock, the
/// cursor's shape and picture, and the monitors and video modes a window can
/// be shown on.
#[cfg(feature = "acacia-window")]
pub mod window {
    pub use acacia_app::script::{PresentMode, WindowMode};
    pub use acacia_core::script::{CursorLockMode, WindowId};
    pub use acacia_window::script::{
        CursorIcon, CursorMode, FileDialogFilter, FileDialogOptions, MonitorInfo, Monitors, MonitorsChangedEvent,
        ScreenOrientation, ScreenOrientations, VideoMode, WindowDescriptor, WindowError, WindowSafeArea, WindowSize,
        WindowTheme,
    };
    pub use acacia_window_script::script::{Cursor, Window};
}
#[cfg(feature = "std")]
pub use acacia_zone::script as zones;
