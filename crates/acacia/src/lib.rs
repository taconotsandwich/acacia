#![forbid(unsafe_code)]
#![cfg_attr(not(feature = "std"), no_std)]
#![warn(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    clippy::alloc_instead_of_core
)]

//! Acacia engine facade: the one engine crate a game's Rust scripts and native
//! plugins of every kind name. Each module is one engine crate's `script`
//! module, the script API that crate declares, except `ui` and `graph`, which
//! are the UI crates whole, and `editor`, the API of editor and importer
//! plugins, one submodule per `Acacia.Editor` namespace taken from the script
//! modules that hold it. `script`, behind the feature of that name, is the API
//! every script is written against. A crate that leaves the feature off links
//! no script API and loads as a library. The feature lattice is generated from
//! the engine-package catalog; every package feature name is an engine package
//! id, the same vocabulary a C# game names in `acacia.toml`.

extern crate alloc;

#[cfg(all(test, not(feature = "std")))]
extern crate std;

pub use acacia_app::script as app;
pub use acacia_core::script as core;
pub use acacia_curve::script as curves;
pub use acacia_dylib::script as plugin;
pub use acacia_ecs::script as ecs;
pub use acacia_loader::script as loader;
pub use acacia_node::script as node;
pub mod profiler;
#[cfg(feature = "script")]
pub use acacia_script_rs::script;

/// What the engine's macros expand through in a game, which names no engine
/// crate but this one. Not an API: its paths change with the macros.
#[doc(hidden)]
pub mod __private {
    #[cfg(feature = "acacia-networking")]
    pub use acacia_net as net;
    #[cfg(feature = "script")]
    pub use acacia_script_rs::__private as script;
}

/// Math primitives: glam's linear-algebra types, canonical geometry bounds, and [`Uuid`].
pub mod mathematics {
    pub use acacia_core::{Aabb2D, Aabb3D, BoundsInt, Frustum, Plane, Rect, RectInt};
    pub use glam::{
        Affine2, Affine3A, BVec2, BVec3, BVec3A, BVec4, BVec4A, DAffine2, DAffine3, DMat2, DMat3, DMat4, DQuat, DVec2,
        DVec3, DVec4, EulerRot, I8Vec2, I8Vec3, I8Vec4, I16Vec2, I16Vec3, I16Vec4, I64Vec2, I64Vec3, I64Vec4, IVec2,
        IVec3, IVec4, Mat2, Mat3, Mat3A, Mat4, Quat, U8Vec2, U8Vec3, U8Vec4, U16Vec2, U16Vec3, U16Vec4, U64Vec2,
        U64Vec3, U64Vec4, UVec2, UVec3, UVec4, Vec2, Vec2Swizzles, Vec3, Vec3A, Vec3Swizzles, Vec4, Vec4Swizzles,
        dmat2, dmat3, dmat4, dquat, dvec2, dvec3, dvec4, i8vec2, i8vec3, i8vec4, i16vec2, i16vec3, i16vec4, i64vec2,
        i64vec3, i64vec4, ivec2, ivec3, ivec4, mat2, mat3, mat3a, mat4, quat, u8vec2, u8vec3, u8vec4, u16vec2, u16vec3,
        u16vec4, u64vec2, u64vec3, u64vec4, uvec2, uvec3, uvec4, vec2, vec3, vec3a, vec4,
    };
    pub use uuid::Uuid;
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

/// `Acacia.Editor`: the API of editor plugins, with `editor`, and of importer
/// plugins, with `editor-assets`, one submodule per `Acacia.Editor` namespace.
#[cfg(any(feature = "editor", feature = "editor-assets"))]
pub mod editor {
    #[cfg(feature = "editor")]
    pub use acacia_editor_rs::script::{EditorEvents, EditorGui, EditorLighting};

    /// `Acacia.Editor.Assets`: the importer API, with `editor-assets`, and asset
    /// postprocessors, with `editor`.
    pub mod assets {
        #[cfg(feature = "editor-assets")]
        pub use acacia_asset::script::{
            AssetKey, AssetRegistryError, ImportAnalysis, ImportAnalysisError, ImportAnalyzeRequest,
            ImportAssetDependency, ImportExecuteRequest, ImportOutput, ImportPrimaryInput, ImportProgressSink,
            ImportProgressUpdate, ImportResult, ImportSourceInput, ImportStage, ImportTarget,
            ImportValidateSettingsRequest, Importer, ImporterMetadata, ImporterRequest, ImporterResponse,
            ImporterSettingField, ImporterSettingType, ImporterSettings, ImporterSettingsSchema, invoke_importer,
        };
        #[cfg(feature = "editor")]
        pub use acacia_editor_rs::script::AssetPostprocessor;
    }

    /// `Acacia.Editor.Authoring`: editor tools and asset previews.
    #[cfg(feature = "editor")]
    pub mod authoring {
        pub use acacia_editor_rs::script::{
            AssetPreviewProvider, EditorTool, EditorTools, ToolDrawContext, ToolKeyEvent,
        };
    }

    /// `Acacia.Editor.Build`: build processors.
    #[cfg(feature = "editor")]
    pub mod build {
        pub use acacia_editor_rs::script::{BuildPipeline, BuildProcessor};
    }

    /// `Acacia.Editor.Inspection`: component editors and field drawers.
    #[cfg(feature = "editor")]
    pub mod inspection {
        pub use acacia_editor_rs::script::{
            ComponentEditor, FieldDrawer, FieldHandle, InspectorGui, InspectorTarget, PropertyValue, ValidationResult,
        };
    }

    /// `Acacia.Editor.Persistence`: options sections and the save browser.
    #[cfg(feature = "editor")]
    pub mod persistence {
        pub use acacia_editor_rs::script::{OptionsSection, SaveBrowser, SaveBrowserEntry};
    }

    /// `Acacia.Editor.Settings`: settings pages.
    #[cfg(feature = "editor")]
    pub mod settings {
        pub use acacia_editor_rs::script::SettingsPage;
    }

    /// `Acacia.Editor.Viewports`: gizmos, handles and overlays.
    #[cfg(feature = "editor")]
    pub mod viewports {
        pub use acacia_editor_rs::script::{
            EditorGizmos, EditorHandles, EditorOverlay, HandleChange, HandleInteraction,
        };
    }

    /// `Acacia.Editor.Windows`: editor windows.
    #[cfg(feature = "editor")]
    pub mod windows {
        pub use acacia_editor_rs::script::{EditorWindow, EditorWindows};
    }
}
#[cfg(feature = "acacia-environment3d")]
pub use acacia_environment::script as environments;
#[cfg(feature = "acacia-rendering")]
pub use acacia_gizmos::script as gizmos;
#[cfg(feature = "acacia-rendering")]
pub use acacia_gpu::script as gpu;
#[cfg(feature = "acacia-graph")]
pub use acacia_graph_view_ui as graph;
#[cfg(feature = "acacia-http-server")]
pub use acacia_http_server::script as http;
#[cfg(feature = "acacia-input")]
pub use acacia_input::script as input;
#[cfg(feature = "acacia-lighting2d")]
pub use acacia_light2d::script as lighting2d;
#[cfg(feature = "acacia-rendering3d")]
pub use acacia_light3d::script as lighting3d;
#[cfg(feature = "acacia-rendering3d")]
pub use acacia_line::script as line;
#[cfg(feature = "acacia-rendering3d")]
pub use acacia_material::script as material;
#[cfg(feature = "acacia-rendering3d")]
pub use acacia_mesh::script as mesh;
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
#[cfg(feature = "acacia-physics2d")]
pub use acacia_physics2d::script as physics2d;
#[cfg(feature = "acacia-physics3d")]
pub use acacia_physics3d::script as physics3d;
#[cfg(feature = "acacia-post")]
pub use acacia_post::script as post;
#[cfg(feature = "acacia-rendering")]
pub use acacia_render::script as rendering;
#[cfg(feature = "acacia-rendering2d")]
pub use acacia_render2d::script as rendering2d;
#[cfg(feature = "acacia-rendering3d")]
pub use acacia_render3d::script as rendering3d;
#[cfg(feature = "acacia-persistence")]
pub use acacia_storage::script as persistence;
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
// `ui` and `graph` are whole crates, not script modules, until the UI API
// review settles what a script names there.
#[cfg(feature = "acacia-ui")]
pub use acacia_ui as ui;
#[cfg(any(feature = "acacia-particles2d", feature = "acacia-particles3d"))]
pub use acacia_vfx::script as particles;
#[cfg(feature = "acacia-video")]
pub use acacia_video::script as video;
#[cfg(feature = "acacia-water")]
pub use acacia_water::script as water;
#[cfg(feature = "acacia-window")]
pub use acacia_window::script as window;
