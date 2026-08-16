#[cfg(not(target_arch = "wasm32"))]
use crate::RuntimeError;

#[derive(Debug, Clone)]
#[cfg_attr(
    any(not(feature = "acacia-rendering"), feature = "server"),
    allow(dead_code)
)]
pub(crate) struct RuntimeGraphicsConfig {
    pub(crate) device_preference: acacia_loader::GraphicsPreference,
    pub(crate) software_adapter: acacia_loader::SoftwareAdapterPolicy,
}

impl Default for RuntimeGraphicsConfig {
    fn default() -> Self {
        Self {
            device_preference: acacia_loader::GraphicsPreference::Auto,
            software_adapter: acacia_loader::SoftwareAdapterPolicy::Forbid,
        }
    }
}

#[cfg(all(feature = "acacia-rendering", not(feature = "server")))]
impl RuntimeGraphicsConfig {
    pub(crate) fn to_gpu_config(&self) -> acacia_gpu::GraphicsConfig {
        let preference = match self.device_preference {
            acacia_loader::GraphicsPreference::Auto => acacia_gpu::DevicePreference::Auto,
            acacia_loader::GraphicsPreference::Performance => {
                acacia_gpu::DevicePreference::Performance
            }
            acacia_loader::GraphicsPreference::Efficiency => {
                acacia_gpu::DevicePreference::Efficiency
            }
        };
        let software = match self.software_adapter {
            acacia_loader::SoftwareAdapterPolicy::Forbid => {
                acacia_gpu::SoftwareAdapterPolicy::Forbid
            }
            acacia_loader::SoftwareAdapterPolicy::Require => {
                acacia_gpu::SoftwareAdapterPolicy::Require
            }
        };
        acacia_gpu::GraphicsConfig {
            adapter: acacia_gpu::AdapterSelection {
                preference,
                software,
            },
            ..acacia_gpu::GraphicsConfig::default()
        }
    }
}

#[derive(Debug)]
pub(crate) struct RuntimeConfig {
    pub(crate) project_name: String,
    #[cfg_attr(
        any(not(feature = "acacia-rendering"), feature = "server"),
        allow(dead_code)
    )]
    pub(crate) graphics: RuntimeGraphicsConfig,
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub(crate) startup_world: Option<String>,
    pub(crate) startup_node_bin: Option<String>,
    /// Engine package IDs enabled for this build. Populated by the CLI from
    /// `acacia.toml`'s `[engine.packages].enabled` after dependency closure.
    pub(crate) engine_packages: Vec<String>,
    /// Data-dir-relative ProjectSettings files to fetch on browser builds,
    /// populated by the CLI. Native builds continue scanning settings/project/.
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    pub(crate) project_settings: Vec<String>,
    /// Project-configured iso projection angle in degrees, sourced from
    /// `settings/project/rendering_2d.acaciadata`'s `isometric_angle`. The runtime installs
    /// `IsometricProjection::from_angle_degrees(angle)` before `SpritePlugin`
    /// runs when the `acacia-rendering2d` package is enabled.
    #[cfg_attr(not(feature = "acacia-rendering2d"), allow(dead_code))]
    pub(crate) isometric_angle: Option<f32>,
    /// Project-configured YSort/IsometricSort depth scale, sourced from
    /// `settings/project/rendering_2d.acaciadata`'s `y_sort_scale`. The runtime installs
    /// `YSortScale(scale)` before `SpritePlugin` runs when the `rendering-2d`
    /// package is enabled.
    #[cfg_attr(not(feature = "acacia-rendering2d"), allow(dead_code))]
    pub(crate) y_sort_scale: Option<f32>,
    #[cfg_attr(not(feature = "acacia-persistence"), allow(dead_code))]
    pub(crate) max_save_slots: u32,
    #[cfg_attr(not(feature = "acacia-persistence"), allow(dead_code))]
    pub(crate) persistence_encryption: String,
    #[cfg_attr(not(feature = "acacia-persistence"), allow(dead_code))]
    pub(crate) persistence_integrity: String,
    #[cfg_attr(
        any(target_arch = "wasm32", not(feature = "acacia-persistence")),
        allow(dead_code)
    )]
    pub(crate) persistence_secret_key_env: Option<String>,
    /// Native plugin names embedded in the release host cargo graph. They have
    /// no dylib path and are registered with the C# DllImport resolver under
    /// the `@main` sentinel. Empty for dev/editor builds.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub(crate) embedded_native_plugins: Vec<String>,
    /// Native C-ABI plugin dylibs to load at boot, keyed by manifest name.
    /// Each value is a data-dir-relative path to the compiled dylib. Populated
    /// by the CLI from `acacia.toml`'s `[native_plugins]`. Loaded (and watched
    /// for hot-reload) by `load_native_plugins`.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub(crate) native_plugins: std::collections::HashMap<String, String>,
    /// The project's selected camera renderer, compiled at build time to a
    /// binary `acacia_render::PipelineConfig` payload. `None` keeps the
    /// plugin-assembled default pipeline. Applied once at boot by
    /// `apply_project_renderer_merge`; only render-capable builds read it.
    #[cfg_attr(
        any(not(feature = "acacia-rendering"), feature = "server"),
        allow(dead_code)
    )]
    pub(crate) renderer_pipeline: Option<Vec<u8>>,
}

impl RuntimeGraphicsConfig {
    fn from_manifest(graphics: acacia_loader::GraphicsManifest) -> Self {
        Self {
            device_preference: graphics.device_preference,
            software_adapter: graphics.software_adapter,
        }
    }
}

impl Default for RuntimeConfig {
    fn default() -> Self {
        Self {
            project_name: String::new(),
            graphics: RuntimeGraphicsConfig::default(),
            startup_world: None,
            startup_node_bin: None,
            engine_packages: vec!["acacia-core".to_string()],
            project_settings: Vec::new(),
            isometric_angle: None,
            y_sort_scale: None,
            max_save_slots: default_max_save_slots(),
            persistence_encryption: default_persistence_encryption(),
            persistence_integrity: default_persistence_integrity(),
            persistence_secret_key_env: None,
            embedded_native_plugins: Vec::new(),
            native_plugins: std::collections::HashMap::new(),
            renderer_pipeline: None,
        }
    }
}

impl RuntimeConfig {
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn default_3d() -> Self {
        Self {
            engine_packages: vec![
                "acacia-core".to_string(),
                "acacia-input".to_string(),
                "acacia-rendering".to_string(),
                "acacia-window".to_string(),
                "acacia-rendering3d".to_string(),
                "acacia-post".to_string(),
                "acacia-ui".to_string(),
                "acacia-physics3d".to_string(),
                "acacia-audio".to_string(),
                "acacia-animation3d".to_string(),
                "acacia-tweening".to_string(),
                "acacia-cameras".to_string(),
                "acacia-persistence".to_string(),
            ],
            ..Self::default()
        }
    }

    pub(crate) fn has_package(&self, id: &str) -> bool {
        self.engine_packages.iter().any(|package| package == id)
    }

    #[cfg_attr(
        any(not(feature = "acacia-rendering"), feature = "server"),
        allow(dead_code)
    )]
    pub(crate) fn has_rendering(&self) -> bool {
        self.has_package("acacia-rendering")
            || self.has_package("acacia-rendering2d")
            || self.has_package("acacia-rendering3d")
            || self.has_package("acacia-ui")
            || self.has_package("acacia-video")
    }

    #[cfg_attr(
        any(not(feature = "internal-window"), feature = "server"),
        allow(dead_code)
    )]
    pub(crate) fn has_window_output(&self) -> bool {
        self.has_package("acacia-window")
    }

    #[cfg_attr(not(feature = "acacia-physics3d"), allow(dead_code))]
    pub(crate) fn has_physics(&self) -> bool {
        self.has_package("acacia-physics2d") || self.has_package("acacia-physics3d")
    }

    #[cfg_attr(not(feature = "internal-particles"), allow(dead_code))]
    pub(crate) fn has_particles(&self) -> bool {
        self.has_package("acacia-particles2d") || self.has_package("acacia-particles3d")
    }

    /// A project is 2D-only when it opts into `acacia-rendering2d` and not
    /// `acacia-rendering3d`. Such projects skip the 3D material pipelines, which
    /// bind up to 6 descriptor sets and exceed the `maxBoundDescriptorSets`
    /// minimum of 4 that mobile Vulkan (and the Android emulator's SwiftShader)
    /// enforce, and render through the 2D pipeline instead.
    // Used by the 2D-only plugin gate (`acacia-rendering2d`, non-server) and, with
    // the C# host present, by the startup renderer merge. A scripting-stripped
    // build with no 2D pipeline (headless/render3d-only) references neither.
    #[cfg_attr(
        any(feature = "server", not(feature = "acacia-rendering2d")),
        allow(dead_code)
    )]
    pub(crate) fn is_2d_only(&self) -> bool {
        self.has_package("acacia-rendering2d") && !self.has_package("acacia-rendering3d")
    }
}

impl RuntimeConfig {
    /// Rebuild a [`RuntimeConfig`] from the baked binary runtime manifest
    /// (`data/runtime.bin`) produced by `acacia-build`. This is the sole decode
    /// path for the manifest on both native and web; there is no text parse.
    pub(crate) fn from_manifest(manifest: acacia_loader::RuntimeManifest) -> Self {
        Self {
            project_name: manifest.project_name,
            startup_world: manifest.startup_world,
            startup_node_bin: manifest.startup_node_bin,
            engine_packages: manifest.engine_packages,
            project_settings: manifest.project_settings,
            graphics: RuntimeGraphicsConfig::from_manifest(manifest.graphics),
            isometric_angle: manifest.isometric_angle,
            y_sort_scale: manifest.y_sort_scale,
            max_save_slots: manifest.max_save_slots,
            persistence_encryption: manifest.persistence_encryption,
            persistence_integrity: manifest.persistence_integrity,
            persistence_secret_key_env: manifest.persistence_secret_key_env,
            embedded_native_plugins: manifest.embedded_native_plugins,
            native_plugins: manifest.native_plugins.into_iter().collect(),
            renderer_pipeline: manifest.renderer_pipeline,
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn load(data_dir: &std::path::Path) -> Result<Self, RuntimeError> {
        let path = data_dir.join("runtime.bin");
        let bytes = std::fs::read(&path)?;
        let manifest = acacia_loader::binary_manifest::from_bytes(&bytes)?;
        Ok(Self::from_manifest(manifest))
    }
}

fn default_max_save_slots() -> u32 {
    10
}

fn default_persistence_encryption() -> String {
    "none".to_string()
}

fn default_persistence_integrity() -> String {
    "none".to_string()
}
