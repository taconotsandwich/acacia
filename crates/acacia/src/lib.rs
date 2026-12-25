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
//! declare. The core tier modules (`app`, `core`, `ecs`, `loader`, `node`,
//! `plugin`, `tree`) and `script` are one crate's `script` module each;
//! `curves` lists the items of `acacia-curve`'s and `acacia-spline`'s, which C#
//! keeps in one namespace. Every other module is one `Acacia.Engine` namespace:
//! a crate's whole `script` module when it holds that namespace alone, or the
//! items of several crates' `script` modules that C# keeps in the namespace,
//! listed by name. `editor` is the API of editor and importer plugins, one
//! submodule per `Acacia.Editor` namespace taken from the script modules that
//! hold it. `script`, behind the feature of that name, is the API every script
//! is written against. A crate that leaves the feature off links no script API
//! and loads as a library. The feature lattice is generated from the
//! engine-package catalog; every package feature name is an engine package id,
//! the same vocabulary a C# game names in `acacia.toml`.

extern crate alloc;

pub use acacia_app::script as app;
pub use acacia_core::script as core;
pub use acacia_dylib::script as plugin;
pub use acacia_ecs::script as ecs;
pub use acacia_loader::script as loader;
pub use acacia_node::script as node;
#[cfg(feature = "script")]
pub use acacia_script_rs::script;
/// `Acacia.Testing`: the project test SDK `#[acacia_test]` cases are written
/// against, which `acacia test` runs in a host, and `ScriptHarness`, the world
/// a plain `cargo test` attaches scripts to and drives. A game turns
/// `test-harness` on in its `[dev-dependencies]` and its `acacia-tests`
/// feature alone, so no player build carries it.
#[cfg(feature = "test-harness")]
pub use acacia_test::script as testing;
pub use acacia_tree::script as tree;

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
    #[cfg(feature = "editor-assets")]
    pub use acacia_dylib::__private as plugin;
    #[cfg(feature = "editor")]
    pub use acacia_editor_rs::__private as editor;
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

/// `Acacia.Engine.Mathematics`: the `acacia-core` scalar helpers, bounds,
/// shapes, rays and their intersection tests, colors, seeded [`Random`] and
/// [`Noise`]; the glam types that have a C# counterpart or that a script
/// signature names, and [`EulerRot`], which `Quat::from_euler` and
/// `Quat::to_euler` take; and [`Uuid`].
pub mod mathematics {
    pub use acacia_core::script::{
        Aabb3D, BoundsInt, Capsule, Circle, Color, Color32, Frustum, Geometry2D, Geometry3D, Noise, OrientedBox, Plane,
        Random, Ray, Ray2D, Rect, RectInt, Sphere, Triangle, approximately, delta_angle, inverse_lerp, lerp,
        lerp_angle, move_towards_angle, ping_pong, remap, smooth_damp, smooth_step,
    };
    pub use glam::{
        Affine2, Affine3A, BVec2, BVec3, EulerRot, IVec2, IVec3, Mat3, Mat4, Quat, UVec2, Vec2, Vec3, Vec4,
    };
    pub use uuid::Uuid;
}

/// `Acacia.Engine.Animation`: the playback handles, graph parameter and slot
/// handles, tag events, checkpoints, bone masks, root motion and ragdoll types
/// the 2D and 3D animation packages share.
#[cfg(any(feature = "acacia-animation2d", feature = "acacia-animation3d"))]
pub mod animation {
    pub use acacia_animation_core::script::{
        AnimationBool, AnimationCheckpoint, AnimationCheckpointError, AnimationFade, AnimationFloat, AnimationInt,
        AnimationLodMode, AnimationNodeId, AnimationParameterId, AnimationRestart, AnimationSeekEvents, AnimationSlot,
        AnimationSlotId, AnimationState, AnimationSync, AnimationTag, AnimationTagEvent, AnimationTrigger,
        AnimationUpdateMode, BoneIndex, BoneMask, GraphInstanceError, MontageSection, MontageSectionError,
        ParameterLayout, RagdollPhase, RootMotionMode, SlotReplacement, TagEventType,
    };
    #[cfg(any(feature = "acacia-physics2d", feature = "acacia-physics3d"))]
    pub use acacia_animation_core::script::{RagdollState, RagdollTransitionError};
    pub use acacia_core::script::{
        PlaybackContribution, PlaybackHandle, PlaybackOwner, PlaybackResult, PlaybackStatus, PlaybackStop,
    };
}
#[cfg(feature = "acacia-animation2d")]
pub use acacia_animation2d::script as animation2d;
#[cfg(feature = "acacia-animation3d")]
pub use acacia_animation3d::script as animation3d;
#[cfg(feature = "acacia-audio")]
pub use acacia_audio::script as audio;
#[cfg(feature = "acacia-behavior")]
pub use acacia_behavior::script as behavior;
#[cfg(feature = "acacia-cloth")]
pub use acacia_cloth_runtime::script as cloth;
#[cfg(feature = "acacia-collections")]
pub use acacia_collections::script as collections;

/// `Acacia.Engine.Compute`: compute shaders and buffers, the shader asset
/// they come from, and asynchronous GPU readback.
#[cfg(feature = "acacia-compute")]
pub mod compute {
    pub use acacia_compute::script::{
        AsyncGpuReadback, ComputeBuffer, ComputeBufferError, ComputeShader, ComputeShaderError,
    };
    pub use acacia_gpu::script::{ComputeBufferType, GpuReadbackRequest};
    pub use acacia_shader::script::Shader;
}

/// `Acacia.Editor`: the API of editor plugins, with `editor`, and of importer
/// plugins, with `editor-assets`, one submodule per `Acacia.Editor` namespace.
#[cfg(any(feature = "editor", feature = "editor-assets"))]
pub mod editor {
    #[cfg(feature = "editor")]
    pub use acacia_editor_rs::script::{
        CssStyleDeclaration, Document, DomTokenList, EditorContextError, EditorDomError, EditorEvent, EditorEventError,
        EditorEventKind, EditorEvents, EditorGui, EditorGuiError, EditorLighting, EditorLightingError, Element,
    };

    /// `Acacia.Editor.Assets`: the importer API, with `editor-assets`, and asset
    /// postprocessors, with `editor`.
    pub mod assets {
        #[cfg(feature = "editor-assets")]
        pub use acacia_asset::script::{
            AssetKey, AssetRegistryError, AssetUriError, ImportActionIdentity, ImportActionIdentityError,
            ImportAnalysis, ImportAnalysisError, ImportAnalyzeRequest, ImportAnalyzeRequestError,
            ImportAssetDependency, ImportExecuteRequest, ImportExecuteRequestError, ImportOutput, ImportPrimaryInput,
            ImportProgressSink, ImportProgressUpdate, ImportProgressUpdateError, ImportResult, ImportRole,
            ImportSourceInput, ImportStage, ImportTarget, ImportValidateSettingsRequest, Importer,
            ImporterActionIdentity, ImporterImplementation, ImporterMetadata, ImporterRequest, ImporterResponse,
            ImporterSettingField, ImporterSettingType, ImporterSettings, ImporterSettingsError, ImporterSettingsSchema,
            RuntimeRole, Sha256Digest, Sha256DigestParseError, TextureFormatOverride, invoke_importer,
        };
        #[cfg(feature = "editor")]
        pub use acacia_editor_rs::script::{
            AssetChangeEvent, AssetChangeKind, AssetChanges, AssetPostprocessor, AssetPreviewAnswer, AssetPreviewAsset,
            AssetPreviewRequest, AssetPreviewState,
        };
    }

    /// `Acacia.Editor.Authoring`: editor tools and asset previews.
    #[cfg(feature = "editor")]
    pub mod authoring {
        pub use acacia_editor_rs::script::{
            AssetPreviewProvider, DeclaredEditorTool, EditorTool, EditorToolDescriptor, EditorTools, ToolDrawContext,
            ToolDrawError, ToolKeyEvent, ToolModifiers, ToolPointerButton, ToolPointerEvent, ToolPointerPhase,
            ToolResponse,
        };
    }

    /// `Acacia.Editor.Build`: build processors.
    #[cfg(feature = "editor")]
    pub mod build {
        pub use acacia_editor_rs::script::{
            BuildConfiguration, BuildOptions, BuildPipeline, BuildPipelineError, BuildProcessor, BuildProfile,
            BuildProfileId, BuildReport, BuildResultKind, BuildStageTiming, BuildTarget, BundleSizeGroup,
            BundleSizeSummary,
        };
    }

    /// `Acacia.Editor.Graphs`: graph domain authoring, sessions, live state and node previews.
    #[cfg(feature = "editor")]
    pub mod graphs {
        pub use acacia_editor_rs::script::{
            ConnectionDecision, ConnectionEnd, DescriptorId, DescriptorKey, DescriptorRef, DiagnosticSeverity,
            DynamicPortPolicy, EdgeId, EdgeKindDescriptor, GraphActionError, GraphActionOutcome, GraphAssetValue,
            GraphCapabilities, GraphChoice, GraphCommand, GraphContextAction, GraphContextActionExecution,
            GraphContextTarget, GraphDiagnostic, GraphDiagnostics, GraphDocument, GraphEdge, GraphEdgeLiveState,
            GraphEditOutcome, GraphEditor, GraphEditorError, GraphEditorSnapshot, GraphElementId, GraphEndpoint,
            GraphFragment, GraphGroup, GraphId, GraphImportState, GraphListValue, GraphLiveAdapter, GraphLiveContext,
            GraphLiveReading, GraphLiveRecord, GraphLiveRevision, GraphLiveSnapshot, GraphLiveState, GraphLiveStatus,
            GraphLiveTarget, GraphLiveTargetReading, GraphMapValue, GraphNode, GraphNodeCreateOption,
            GraphNodeLiveState, GraphNodePreviewAnswer, GraphNodePreviewMode, GraphNodePreviewPayload,
            GraphNodePreviewProvider, GraphNodePreviewRequest, GraphNodePreviewSpec, GraphNote, GraphPointSurface,
            GraphPort, GraphQuickFix, GraphSchema, GraphSchemaProvider, GraphSessionHandle, GraphSessionId,
            GraphSessionSummary, GraphSubgraphDescriptor, GraphSubgraphPort, GraphSubgraphSpec, GraphTemplate,
            GraphTypeDescriptor, GraphValue, GraphVariable, GraphViewState, GroupId, NodeCapabilities, NodeId,
            NodeKindDescriptor, NoteId, PortCapacity, PortDescriptor, PortDirection, PortFlags, PortId,
            PortOrientation, PropertyChoice, PropertyChoiceSource, PropertyDescriptor, TransactionId, VariableId,
            VariableScope, VariableTypeDescriptor, graph_live_adapter, graph_node_preview_provider, graph_schema,
        };
    }

    /// `Acacia.Editor.Inspection`: component editors and field drawers.
    #[cfg(feature = "editor")]
    pub mod inspection {
        pub use acacia_editor_rs::script::{
            ComponentEditor, FieldDrawer, FieldHandle, InspectorFieldError, InspectorGui, InspectorGuiError,
            InspectorTarget, InspectorTargetError, InspectorValue, InspectorWriteValue, PropertyValue,
            ValidationResult,
        };
    }

    /// `Acacia.Editor.Persistence`: options sections and the save browser.
    #[cfg(feature = "editor")]
    pub mod persistence {
        pub use acacia_editor_rs::script::{
            OptionsSection, PersistenceFieldSchema, PersistenceRegistry, PersistenceTypeSchema, SaveBrowser,
            SaveBrowserEntry, TreeObject,
        };
    }

    /// `Acacia.Editor.Routes`: the routes an editor script serves.
    #[cfg(feature = "editor")]
    pub mod routes {
        pub use acacia_editor_rs::script::{RouteError, RouteKind, RouteSchema, RouteScope, route};
    }

    /// `Acacia.Editor.Settings`: settings pages.
    #[cfg(feature = "editor")]
    pub mod settings {
        pub use acacia_editor_rs::script::{SettingsPage, SettingsPageError};
    }

    /// `Acacia.Editor.Viewports`: gizmos, handles and overlays.
    #[cfg(feature = "editor")]
    pub mod viewports {
        pub use acacia_editor_rs::script::{
            EditorGizmos, EditorHandles, EditorOverlay, GizmoDrawError, HandleChange, HandleInteraction,
        };
    }

    /// `Acacia.Editor.Windows`: editor windows.
    #[cfg(feature = "editor")]
    pub mod windows {
        pub use acacia_editor_rs::script::{
            EditorWindow, EditorWindowError, EditorWindows, WindowHandle, WindowProperties,
        };
    }
}
#[cfg(feature = "acacia-environment3d")]
pub use acacia_environment::script as environments;
#[cfg(feature = "acacia-rendering")]
pub use acacia_gizmos::script as gizmos;
#[cfg(feature = "acacia-http-server")]
pub use acacia_http_server::script as http;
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
    pub use acacia_ecs::script::CollisionFilter;
    #[cfg(feature = "acacia-physics2d")]
    pub use acacia_physics2d::script::PhysicsLayerMask;
    #[cfg(all(not(feature = "acacia-physics2d"), feature = "acacia-physics3d"))]
    pub use acacia_physics3d::script::PhysicsLayerMask;
}
#[cfg(feature = "acacia-physics2d")]
pub use acacia_physics2d::script as physics2d;
#[cfg(feature = "acacia-physics3d")]
pub use acacia_physics3d::script as physics3d;

/// `Acacia.Engine.Post`: the shared post-processing features, their
/// overrides and modes.
#[cfg(feature = "acacia-post")]
pub mod post {
    pub use acacia_post::script::{
        AcaciaAntiAliasingFeature, AcaciaBloomFeature, AcaciaColorGradingFeature, AcaciaCompositeFeature,
        AcaciaTonemapFeature, AntiAliasing, AntiAliasingMode, BloomOverride, ColorGradingMode, ColorGradingOverride,
        TonemapOverride,
    };
    #[cfg(feature = "acacia-rendering3d")]
    pub use acacia_post::script::{DepthOfFieldOverride, MotionBlurOverride};
}

/// `Acacia.Engine.Rendering`: cameras' clear and viewport settings, textures,
/// color space, render layer masks and the render and sort layer settings.
#[cfg(feature = "acacia-rendering")]
pub mod rendering {
    pub use acacia_app::script::{ColorSpace, RenderLayerMask, RenderLayerSettings};
    pub use acacia_core::script::{TextureKind, TextureRef, TextureWrapMode};
    pub use acacia_gpu::script::{RenderTexture, RuntimeTexture, TextureFilterMode, TextureFormat};
    pub use acacia_image::script::Texture;
    pub use acacia_render::script::{
        AcaciaRenderCamera, AcaciaRenderFeature, AcaciaRenderPipeline, AcaciaRenderPipelineFrame, BlitDesc, BlurDesc,
        CameraClearMode, CameraRenderOverrides, CameraSourceKind, CameraViewport, ClearDesc, ComputeDispatchDesc,
        ComputePassBuilder, CullingParams, CullingResults, DrawMeshDesc, GraphBufferDesc, GraphBufferUsage,
        GraphTextureDesc, GraphTextureSize, Graphics, GraphicsError, MaterialPassTag, MsaaSampleCount,
        PrimitiveTopology, RasterPassBuilder, RenderBufferHandle, RenderGraph, RenderGraphContext, RenderGraphError,
        RenderPassEvent, RenderPipelineEvent, RenderPipelineEventKind, RenderPipelineEvents, RenderSortCriteria,
        RenderStateBlock, RenderTextureAsset, RenderTextureHandle, RendererListDesc, RenderingPaths, ScreenSize,
        SortLayerSettings, TextRenderer,
    };
    pub use acacia_text::script::Font;
}
#[cfg(feature = "acacia-rendering2d")]
pub use acacia_render2d::script as rendering2d;

/// `Acacia.Engine.Rendering3D`: 3D cameras, materials, meshes, lines and
/// trails, decals, skinning and the 3D render settings.
#[cfg(feature = "acacia-rendering3d")]
pub mod rendering3d {
    pub use acacia_core::script::{FilterMode, SkinInfluence, SkinInfluences, SkinInfluencesError};
    pub use acacia_line::script::{LineAlignment, LineRenderer, TextureMode, TrailRenderer};
    pub use acacia_material::script::{ContactShadowOverride, DiffusionProfile};
    pub use acacia_mesh::script::Mesh;
    pub use acacia_post::script::TemporalAntiAliasingQuality;
    pub use acacia_render::script::{CameraRenderType, EnvironmentEffects, ExposureMode, RenderingPath};
    pub use acacia_render3d::script::{
        BillboardRenderer, Camera3D, CameraLens, CloudQuality, Decal, DecalChannels, ExposureMetering,
        ExposureOverride, ExposureSettings, GlobalIllumination, MaterialId, MaterialOverrideError, MaterialOverrides,
        MaterialPropertyKey, MeshFilter, MeshRenderer, ProjectionType, SkinnedMeshRenderer, SkyEnvironmentUpdate,
        lit_material_keys, pbr_material_keys, stylized_material_keys, unlit_material_keys,
    };
}

/// `Acacia.Engine.Persistence`: save slots and options.
#[cfg(feature = "acacia-persistence")]
pub mod persistence {
    pub use acacia_core::script::{
        AutoSaveConfig, PersistenceError, SaveMetadata, SaveReadResult, SaveSlotInfo, SaveStorageAvailability,
        SaveStorageStatus, SaveTask, SaveThumbnail,
    };
    #[cfg(feature = "script")]
    pub use acacia_script_rs::script::{Options, OptionsType, SaveSystem};
}
#[cfg(feature = "acacia-terrain2d")]
pub use acacia_terrain_runtime::script::terrain2d;
#[cfg(feature = "acacia-terrain3d")]
pub use acacia_terrain_runtime::script::terrain3d;
#[cfg(feature = "acacia-tilemap")]
pub use acacia_tilemap::script::tilemap2d;
#[cfg(feature = "acacia-tilemap3d")]
pub use acacia_tilemap::script::tilemap3d;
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

/// `Acacia.Engine.Window`: windows, their modes and the cursor lock.
#[cfg(feature = "acacia-window")]
pub mod window {
    pub use acacia_app::script::{PresentMode, WindowMode};
    pub use acacia_core::script::CursorLockMode;
    pub use acacia_window::script::{WindowDescriptor, WindowError, WindowId, WindowTheme};
    pub use acacia_window_script::script::Window;
}
#[cfg(feature = "std")]
pub use acacia_zone::script as zones;
