#[cfg(not(target_arch = "wasm32"))]
use crate::RuntimeError;

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    any(not(feature = "acacia-render"), feature = "server"),
    allow(dead_code)
)]
pub(crate) struct RuntimeGraphicsConfig {
    #[serde(default = "default_graphics_backend")]
    pub(crate) backend: String,
    #[serde(default = "default_auto")]
    pub(crate) device_preference: String,
    #[serde(default = "default_software_adapter")]
    pub(crate) software_adapter: String,
    #[serde(default)]
    pub(crate) adapter_index: Option<u32>,
}

impl Default for RuntimeGraphicsConfig {
    fn default() -> Self {
        Self {
            backend: default_graphics_backend(),
            device_preference: default_auto(),
            software_adapter: default_software_adapter(),
            adapter_index: None,
        }
    }
}

#[cfg(all(feature = "acacia-render", not(feature = "server")))]
impl RuntimeGraphicsConfig {
    pub(crate) fn to_gpu_config(&self) -> Result<acacia_gpu::GraphicsConfig, String> {
        let startup = match self.backend.as_str() {
            "wgpu" | "metal" => acacia_gpu::StartupBackend::Named(self.backend.clone()),
            value => return Err(format!("unknown graphics backend '{value}'")),
        };
        let preference = match self.device_preference.as_str() {
            "auto" => acacia_gpu::DevicePreference::Auto,
            "performance" => acacia_gpu::DevicePreference::Performance,
            "efficiency" => acacia_gpu::DevicePreference::Efficiency,
            value => return Err(format!("unknown graphics device preference '{value}'")),
        };
        let software = match self.software_adapter.as_str() {
            "forbid" => acacia_gpu::SoftwareAdapterPolicy::Forbid,
            "allow_fallback" => acacia_gpu::SoftwareAdapterPolicy::AllowFallback,
            "require" => acacia_gpu::SoftwareAdapterPolicy::Require,
            value => return Err(format!("unknown software adapter policy '{value}'")),
        };
        Ok(acacia_gpu::GraphicsConfig {
            selection: acacia_gpu::GraphicsSelection {
                startup,
                adapter: acacia_gpu::AdapterSelection {
                    preference,
                    software,
                    forced_adapter_index: self.adapter_index,
                },
            },
            ..acacia_gpu::GraphicsConfig::default()
        })
    }
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RuntimeConfig {
    #[serde(default)]
    pub(crate) project_name: String,
    #[serde(default)]
    #[cfg_attr(
        any(not(feature = "acacia-render"), feature = "server"),
        allow(dead_code)
    )]
    pub(crate) graphics: RuntimeGraphicsConfig,
    #[serde(default)]
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub(crate) startup_world: Option<String>,
    #[serde(default)]
    pub(crate) startup_node_bin: Option<String>,
    /// Engine package IDs enabled for this build. Populated by the CLI from
    /// `acacia.toml`'s `[engine.packages].enabled` after dependency closure.
    #[serde(default)]
    pub(crate) engine_packages: Vec<String>,
    /// Data-dir-relative ProjectSettings files to fetch on browser builds,
    /// populated by the CLI. Native builds continue scanning settings/project/.
    #[serde(default)]
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    pub(crate) project_settings: Vec<String>,
    /// Project-configured iso projection angle in degrees, sourced from
    /// `settings/project/rendering_2d.acaciadata`'s `isometric_angle`. The runtime installs
    /// `IsometricProjection::from_angle_degrees(angle)` before `SpritePlugin`
    /// runs when the `acacia-render2d` package is enabled.
    #[serde(default)]
    #[cfg_attr(not(feature = "acacia-render2d"), allow(dead_code))]
    pub(crate) isometric_angle: Option<f32>,
    /// Project-configured YSort/IsometricSort depth scale, sourced from
    /// `settings/project/rendering_2d.acaciadata`'s `y_sort_scale`. The runtime installs
    /// `YSortScale(scale)` before `SpritePlugin` runs when the `rendering-2d`
    /// package is enabled.
    #[serde(default)]
    #[cfg_attr(not(feature = "acacia-render2d"), allow(dead_code))]
    pub(crate) y_sort_scale: Option<f32>,
    #[serde(default = "default_max_save_slots")]
    #[cfg_attr(not(feature = "acacia-storage"), allow(dead_code))]
    pub(crate) max_save_slots: u32,
    #[serde(default = "default_persistence_encryption")]
    #[cfg_attr(not(feature = "acacia-storage"), allow(dead_code))]
    pub(crate) persistence_encryption: String,
    #[serde(default = "default_persistence_integrity")]
    #[cfg_attr(not(feature = "acacia-storage"), allow(dead_code))]
    pub(crate) persistence_integrity: String,
    #[serde(default)]
    #[cfg_attr(
        any(target_arch = "wasm32", not(feature = "acacia-storage")),
        allow(dead_code)
    )]
    pub(crate) persistence_secret_key_env: Option<String>,
    /// RELEASE static-linked native plugin names. In release builds the CLI
    /// compiles each native plugin as a `staticlib` and force-links it into the
    /// host executable instead of shipping a dylib, so these have no path:
    /// they are registered with the C# DllImport resolver under the `@main`
    /// sentinel. Populated by the CLI from `acacia.toml`'s `[native_plugins]`
    /// on release builds; empty for dev builds.
    #[serde(default)]
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub(crate) static_native_plugins: Vec<String>,
    /// Native C-ABI plugin dylibs to load at boot, keyed by manifest name.
    /// Each value is a data-dir-relative path to the compiled dylib. Populated
    /// by the CLI from `acacia.toml`'s `[native_plugins]`. Loaded (and watched
    /// for hot-reload) by `load_native_plugins`.
    #[serde(default)]
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub(crate) native_plugins: std::collections::HashMap<String, String>,
}

impl RuntimeGraphicsConfig {
    fn from_manifest(graphics: acacia_loader::GraphicsManifest) -> Self {
        Self {
            backend: graphics.backend,
            device_preference: (match graphics.device_preference {
                acacia_loader::GraphicsPreference::Auto => "auto",
                acacia_loader::GraphicsPreference::Performance => "performance",
                acacia_loader::GraphicsPreference::Efficiency => "efficiency",
            })
            .to_string(),
            software_adapter: (match graphics.software_adapter {
                acacia_loader::SoftwareAdapterPolicy::Forbid => "forbid",
                acacia_loader::SoftwareAdapterPolicy::AllowFallback => "allow_fallback",
                acacia_loader::SoftwareAdapterPolicy::Require => "require",
            })
            .to_string(),
            adapter_index: graphics.adapter_index,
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
            static_native_plugins: Vec::new(),
            native_plugins: std::collections::HashMap::new(),
        }
    }
}

fn default_graphics_backend() -> String {
    "wgpu".to_string()
}

fn default_auto() -> String {
    "auto".to_string()
}

fn default_software_adapter() -> String {
    "forbid".to_string()
}

impl RuntimeConfig {
    #[cfg(any(target_arch = "wasm32", test))]
    pub(crate) fn default_3d() -> Self {
        Self {
            engine_packages: vec![
                "acacia-core".to_string(),
                "acacia-input".to_string(),
                "acacia-render".to_string(),
                "acacia-window".to_string(),
                "acacia-render3d".to_string(),
                "acacia-ui".to_string(),
                "acacia-physics3d".to_string(),
                "acacia-audio".to_string(),
                "acacia-animation".to_string(),
                "acacia-camera".to_string(),
                "acacia-storage".to_string(),
            ],
            ..Self::default()
        }
    }

    pub(crate) fn has_package(&self, id: &str) -> bool {
        self.engine_packages.iter().any(|package| package == id)
    }

    #[cfg_attr(
        any(not(feature = "acacia-render"), feature = "server"),
        allow(dead_code)
    )]
    pub(crate) fn has_rendering(&self) -> bool {
        self.has_package("acacia-render")
            || self.has_package("acacia-render2d")
            || self.has_package("acacia-render3d")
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

    /// A project is 2D-only when it opts into `acacia-render2d` and not
    /// `acacia-render3d`. Such projects skip the 3D material pipelines, which
    /// bind up to 6 descriptor sets and exceed the `maxBoundDescriptorSets`
    /// minimum of 4 that mobile Vulkan (and the Android emulator's SwiftShader)
    /// enforce, and render through the 2D pipeline instead.
    // Used by the 2D-only plugin gate (`acacia-render2d`, non-server) and, with
    // the C# host present, by the startup renderer merge. A scripting-stripped
    // build with no 2D pipeline (headless/render3d-only) references neither.
    #[cfg_attr(
        any(feature = "server", not(feature = "acacia-render2d")),
        allow(dead_code)
    )]
    pub(crate) fn is_2d_only(&self) -> bool {
        self.has_package("acacia-render2d") && !self.has_package("acacia-render3d")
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
            static_native_plugins: manifest.static_native_plugins,
            native_plugins: manifest.native_plugins.into_iter().collect(),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn load(data_dir: &std::path::Path) -> Result<Self, RuntimeError> {
        let path = data_dir.join("runtime.bin");
        if !path.exists() {
            return Ok(Self::default());
        }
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
