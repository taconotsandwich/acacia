use std::path::{Component, Path, PathBuf};

use acacia_app::SettingsScope;
use acacia_core::SoftwareAdapterPolicy;
use acacia_engine_packages::{EnginePackageDomain, package_spec};
use acacia_loader::{GraphicsManifest, RendererManifest, RuntimeManifest};
use acacia_project::manifest::{PersistenceSection, load_persistence_settings};

use crate::build::BuildContext;
use crate::error::BuildError;

pub(super) fn step_write_runtime_manifest(ctx: &BuildContext) -> Result<(), BuildError> {
    let data_dir = ctx.build_dir.join("data");
    std::fs::create_dir_all(&data_dir)?;
    let startup_world = ctx.manifest.build.startup_world.clone();
    let startup_node_bin = startup_world
        .as_deref()
        .map(packed_node_path_for_startup_world)
        .transpose()?;
    let persistence = load_persistence_settings(&ctx.project_dir)?;
    let protection = persistence_protection(&persistence)?;
    let persistence_secret_key_env = persistence.secret_key_env_name().map(str::to_string);
    if protection.protected && persistence_secret_key_env.is_none() {
        return Err(crate::error::HostBuildError::PersistenceProtectionRequiresSecretKeyEnv.into());
    }

    let manifest = RuntimeManifest {
        engine_identity: ctx.engine_identity.clone(),
        project_name: ctx.manifest.project.name.clone(),
        startup_world,
        startup_node_bin,
        engine_packages: runtime_manifest_engine_packages(ctx),
        project_settings: project_settings_selection(ctx)?.manifest_paths(),
        graphics: GraphicsManifest {
            device_preference: ctx.manifest.graphics.device_preference,
            software_adapter: validate_manifest_software_adapter(ctx.manifest.graphics.software_adapter)?,
        },
        max_save_slots: persistence.max_save_slots,
        persistence_encryption: protection.encryption,
        persistence_integrity: protection.integrity,
        persistence_secret_key_env,
        embedded_native_plugins: ctx.embedded_native_plugins.clone(),
        native_plugins: sorted_native_plugins(&ctx.native_plugin_outputs),
        renderers: project_renderers(ctx)?,
    };
    let bytes = acacia_loader::binary_manifest::encode(&manifest)?;
    std::fs::write(data_dir.join("runtime.bin"), bytes)?;
    Ok(())
}

/// The persistence protection a build bakes into `runtime.bin`, as the
/// runtime spells it.
struct PersistenceProtection {
    encryption: String,
    integrity: String,
    /// Whether either one protects the saves, which needs a secret key.
    protected: bool,
}

#[cfg(feature = "acacia-persistence")]
fn persistence_protection(persistence: &PersistenceSection) -> Result<PersistenceProtection, BuildError> {
    let encryption = persistence
        .encryption
        .parse::<acacia_storage::PersistenceEncryption>()?;
    let integrity = persistence.integrity.parse::<acacia_storage::PersistenceIntegrity>()?;
    Ok(PersistenceProtection {
        encryption: encryption.as_str().to_string(),
        integrity: integrity.as_str().to_string(),
        protected: encryption != acacia_storage::PersistenceEncryption::None
            || integrity != acacia_storage::PersistenceIntegrity::None,
    })
}

/// acacia-build links acacia-storage only with the acacia-persistence
/// package; a build without it bakes unprotected saves or fails.
#[cfg(not(feature = "acacia-persistence"))]
fn persistence_protection(persistence: &PersistenceSection) -> Result<PersistenceProtection, BuildError> {
    for (setting, value) in [
        ("encryption", &persistence.encryption),
        ("integrity", &persistence.integrity),
    ] {
        if value != "none" {
            return Err(crate::error::HostBuildError::PersistencePackageNotCompiled {
                setting,
                value: value.clone(),
            }
            .into());
        }
    }
    Ok(PersistenceProtection {
        encryption: "none".to_string(),
        integrity: "none".to_string(),
        protected: false,
    })
}

#[cfg(feature = "acacia-rendering")]
fn project_renderers(ctx: &BuildContext) -> Result<RendererManifest, BuildError> {
    acacia_render::config::compile_project_renderers(
        &ctx.project_dir,
        &ctx.import_target()?,
        ctx.engine_packages.enabled(),
    )
    .map_err(Into::into)
}

/// acacia-build links acacia-render only with the acacia-rendering package. A
/// project it builds then draws with no camera, so it compiles no renderers.
#[cfg(not(feature = "acacia-rendering"))]
fn project_renderers(_ctx: &BuildContext) -> Result<RendererManifest, BuildError> {
    Ok(RendererManifest::default())
}

fn runtime_manifest_engine_packages(ctx: &BuildContext) -> Vec<String> {
    ctx.engine_packages
        .enabled()
        .iter()
        .filter(|package| match package_spec(package.as_str()) {
            Some(spec) => !matches!(
                spec.domain,
                EnginePackageDomain::Tooling | EnginePackageDomain::BuildFoundation | EnginePackageDomain::Platform
            ),
            None => true,
        })
        .cloned()
        .collect()
}

/// Authored settings files the build pipeline itself consumes rather than
/// staging for the runtime: `persistence` bakes into `runtime.bin`. It has no runtime
/// `SettingsProvider`, and the
/// player's settings loader rejects any staged key without a provider, so
/// staging them would fail every boot. Provider-owned keys whose registering
/// package may be compiled out of the player are gated separately by
/// [`PROVIDER_OWNED_SETTINGS`].
const AUTHORING_CONSUMED_SETTINGS: &[(SettingsScope, &str)] = &[(SettingsScope::Player, "persistence.acaciadata")];

fn is_authoring_consumed_settings(scope: SettingsScope, file_name: &str) -> bool {
    AUTHORING_CONSUMED_SETTINGS
        .iter()
        .any(|(consumed_scope, consumed_name)| *consumed_scope == scope && *consumed_name == file_name)
}

/// A runtime settings key whose `SettingsProvider` is registered only by
/// specific engine packages, listed per build role.
pub(super) struct ProviderOwnedSettings {
    /// The settings file stem, equal to the provider's `SettingsProvider::KEY`.
    pub(super) key: &'static str,
    /// Packages that register the provider for a client build.
    client_packages: &'static [&'static str],
    /// Packages that register the provider for a dedicated-server build.
    server_packages: &'static [&'static str],
}

/// Provider-owned runtime settings and the engine packages that register their
/// `SettingsProvider` at boot, per build role.
///
/// A staged settings file is matched to its provider at boot by file stem; when
/// a build compiles out the package that owns the provider, the runtime
/// `SettingsRegistry` has no provider for that stem and the player hard-fails.
/// So a provider-owned key is staged only when this build's role enables an
/// owning package; otherwise it is skipped with a warning. An empty owner slice
/// means no player of that role registers the provider at all, so the key is
/// never staged for it.
///
/// Keys absent from this table stage unconditionally: the core player/layers
/// settings whose providers every player registers, plus any key a project's own
/// native plugin registers (the build cannot know those package names).
pub(super) const PROVIDER_OWNED_SETTINGS: &[ProviderOwnedSettings] = &[
    ProviderOwnedSettings {
        key: "navigation2d",
        client_packages: &["acacia-navigation2d"],
        server_packages: &["acacia-navigation2d"],
    },
    // InputPlugin registers InputSettings and is `not(feature = "server")`
    // gated, so only client builds carry the provider
    // (crates/acacia-runtime/src/plugins/base/domain.rs). A player built
    // without action maps (`input_maps = false`) still decodes the file and
    // parses its `[input]` table with the same strict struct as the build's
    // input validation. acacia-build links acacia-input only with the input
    // package, so the key is a literal, pinned to
    // `acacia_input::InputSettings::KEY` by a test.
    ProviderOwnedSettings {
        key: "input",
        client_packages: &["acacia-input"],
        server_packages: &[],
    },
    // AudioPlugin registers AudioMixerSettings and is `not(server)` gated
    // (crates/acacia-runtime/src/plugins/base/media.rs). The key is a literal
    // pinned to `acacia_audio::AudioMixerSettings::KEY`, as acacia-build links the
    // audio crate only with its package.
    ProviderOwnedSettings {
        key: "audio_mixer",
        client_packages: &["acacia-audio"],
        server_packages: &[],
    },
    // VideoPlugin registers VideoFilesystemSettings and is `not(server)` gated
    // (crates/acacia-runtime/src/plugins/base/media.rs). acacia-build does not
    // link acacia-video, so the key is a literal; the source of truth for its
    // value is `acacia_video::VideoFilesystemSettings::KEY`.
    ProviderOwnedSettings {
        key: "video_filesystem",
        client_packages: &["acacia-video"],
        server_packages: &[],
    },
    // RenderCorePlugin registers AcaciaRenderPipelineAsset and is `not(server)`
    // gated (crates/acacia-runtime/src/plugins/base/render_support.rs); every
    // rendering package transitively enables acacia-rendering. The key is a
    // literal pinned to `acacia_render::settings::AcaciaRenderPipelineAsset::KEY`,
    // as acacia-build links acacia-render only with its package.
    ProviderOwnedSettings {
        key: "render_pipeline",
        client_packages: &["acacia-rendering"],
        server_packages: &[],
    },
    ProviderOwnedSettings {
        key: "sort_layers",
        client_packages: &["acacia-rendering"],
        server_packages: &[],
    },
    // PhysicsPlugin3D registers PhysicsSettings3D with no server gate, and the
    // package carries its feature in server_runtime_features
    // (crates/acacia-runtime/src/plugins/base/domain.rs). The key is a literal
    // pinned to `acacia_physics3d::PhysicsSettings3D::KEY`.
    ProviderOwnedSettings {
        key: "physics3d",
        client_packages: &["acacia-physics3d"],
        server_packages: &["acacia-physics3d"],
    },
    // PhysicsPlugin2D registers PhysicsSettings2D with no server gate, and the
    // package carries its feature in server_runtime_features
    // (crates/acacia-runtime/src/plugins/packages/data.rs). The key is a
    // literal pinned to `acacia_physics2d::PhysicsSettings2D::KEY`.
    ProviderOwnedSettings {
        key: "physics2d",
        client_packages: &["acacia-physics2d"],
        server_packages: &["acacia-physics2d"],
    },
    // Both dimension plugins call install_navigation_runtime, which registers
    // NavigationSettings (crates/acacia-navigation/src/runtime.rs). Neither plugin
    // has a server gate (crates/acacia-runtime/src/plugins/base/domain.rs).
    // The key is a literal pinned to `acacia_navigation::settings::NavigationSettings::KEY`.
    ProviderOwnedSettings {
        key: "navigation",
        client_packages: &["acacia-navigation2d", "acacia-navigation3d"],
        server_packages: &["acacia-navigation2d", "acacia-navigation3d"],
    },
    // NavigationPlugin3D registers NavigationSettings3D with no server gate, and
    // the package carries its feature in server_runtime_features
    // (crates/acacia-runtime/src/plugins/packages/data.rs). The key is a
    // literal pinned to `acacia_navigation3d::settings::NavigationSettings3D::KEY`.
    ProviderOwnedSettings {
        key: "navigation3d",
        client_packages: &["acacia-navigation3d"],
        server_packages: &["acacia-navigation3d"],
    },
];

/// Owning packages for a provider settings key under this build's role.
fn provider_owner_packages<'a>(ctx: &BuildContext, row: &'a ProviderOwnedSettings) -> &'a [&'static str] {
    if ctx.is_server() {
        row.server_packages
    } else {
        row.client_packages
    }
}

/// Returns the provider-ownership row for a settings file the target player
/// could not decode: either no owning package is enabled for this build's role,
/// or no player registers the provider at all. `None` means the file stages
/// normally.
fn skipped_settings_provider(ctx: &BuildContext, file_stem: &str) -> Option<&'static ProviderOwnedSettings> {
    let row = PROVIDER_OWNED_SETTINGS.iter().find(|row| row.key == file_stem)?;
    if provider_owner_packages(ctx, row)
        .iter()
        .any(|package| ctx.engine_packages.contains(package))
    {
        None
    } else {
        Some(row)
    }
}

/// One runtime settings file the build stages and lists in `runtime.bin`.
pub(super) struct SelectedSettingsFile {
    scope: SettingsScope,
    file_name: String,
}

/// A runtime settings file left out because no package of this build's role
/// registers its provider.
struct SkippedSettingsFile {
    scope: SettingsScope,
    file_name: String,
    row: &'static ProviderOwnedSettings,
    owners: &'static [&'static str],
}

/// The runtime settings files of one build: what `runtime.bin` lists, what
/// staging writes and what input validation reads are all this one selection,
/// so a file is never listed but unstaged, or staged but unlisted. Web boot
/// fetches exactly the files the manifest names
/// (crates/acacia-runtime/src/web/boot_data.rs).
pub(super) struct ProjectSettingsSelection {
    scopes: Vec<SettingsScope>,
    files: Vec<SelectedSettingsFile>,
    skipped: Vec<SkippedSettingsFile>,
}

impl ProjectSettingsSelection {
    /// The selected files as `settings/<scope>/<file>` paths, sorted.
    pub(super) fn manifest_paths(&self) -> Vec<String> {
        let mut paths: Vec<String> = self
            .files
            .iter()
            .map(|file| settings_manifest_path(file.scope, &file.file_name))
            .collect();
        paths.sort();
        paths
    }

    /// Whether `settings/<scope>/<file>` is selected.
    pub(super) fn contains_manifest_path(&self, path: &str) -> bool {
        self.files
            .iter()
            .any(|file| settings_manifest_path(file.scope, &file.file_name) == path)
    }
}

fn settings_manifest_path(scope: SettingsScope, file_name: &str) -> String {
    format!("settings/{}/{file_name}", scope.directory_name())
}

fn select_project_settings(ctx: &BuildContext) -> Result<ProjectSettingsSelection, BuildError> {
    let mut selection = ProjectSettingsSelection {
        scopes: Vec::new(),
        files: Vec::new(),
        skipped: Vec::new(),
    };
    for scope in SettingsScope::RUNTIME {
        let Some(src_dir) = scope.directory(&ctx.project_dir, None).filter(|dir| dir.is_dir()) else {
            continue;
        };
        selection.scopes.push(scope);
        for entry in std::fs::read_dir(&src_dir)? {
            let path = entry?.path();
            if !path.is_file() || path.extension().and_then(|e| e.to_str()) != Some("acaciadata") {
                continue;
            }
            let Some(file_name) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            if is_authoring_consumed_settings(scope, file_name) {
                continue;
            }
            let file_name = file_name.to_string();
            if let Some(stem) = path.file_stem().and_then(|stem| stem.to_str())
                && let Some(row) = skipped_settings_provider(ctx, stem)
            {
                selection.skipped.push(SkippedSettingsFile {
                    scope,
                    file_name,
                    row,
                    owners: provider_owner_packages(ctx, row),
                });
                continue;
            }
            selection.files.push(SelectedSettingsFile { scope, file_name });
        }
    }
    Ok(selection)
}

/// The build's runtime settings selection, computed on first use.
pub(super) fn project_settings_selection(ctx: &BuildContext) -> Result<&ProjectSettingsSelection, BuildError> {
    if let Some(selection) = ctx.project_settings.get() {
        return Ok(selection);
    }
    let selection = select_project_settings(ctx)?;
    Ok(ctx.project_settings.get_or_init(|| selection))
}

/// Stage runtime-authoritative project and player settings into the build data
/// directory so the runtime can apply them at boot. User scope is editor-only.
pub(super) fn step_copy_project_settings(ctx: &BuildContext) -> Result<(), BuildError> {
    let selection = project_settings_selection(ctx)?;
    for scope in &selection.scopes {
        if let Some(dst_dir) = scope.directory(&ctx.build_dir.join("data"), None) {
            std::fs::create_dir_all(dst_dir)?;
        }
    }
    for skipped in &selection.skipped {
        let scope_name = skipped.scope.directory_name();
        let file = &skipped.file_name;
        if skipped.owners.is_empty() {
            eprintln!(
                "  skipping settings/{scope_name}/{file}: no player registers a \
                     settings provider for '{}'",
                skipped.row.key
            );
        } else {
            eprintln!(
                "  skipping settings/{scope_name}/{file}: provider '{}' requires \
                     engine package(s) {} not enabled for this build",
                skipped.row.key,
                skipped.owners.join(", ")
            );
        }
    }
    for file in &selection.files {
        let (Some(src_dir), Some(dst_dir)) = (
            file.scope.directory(&ctx.project_dir, None),
            file.scope.directory(&ctx.build_dir.join("data"), None),
        ) else {
            continue;
        };
        let path = src_dir.join(&file.file_name);
        let text = std::fs::read_to_string(&path)?;
        let table = acacia_app::settings::decode_authored_settings_table(text.as_bytes()).map_err(|source| {
            crate::error::HostBuildError::ParseAuthoredSettings {
                path: path.clone(),
                source,
            }
        })?;
        let bytes = acacia_binary::binary_value::encode(&acacia_binary::Value::Table(table))?;
        std::fs::write(dst_dir.join(&file.file_name), bytes)?;
    }

    eprintln!("  staged {} project settings files", selection.files.len());
    Ok(())
}

fn packed_node_path_for_startup_world(path: &str) -> Result<String, BuildError> {
    let project_relative = validated_startup_world_path(path)?;
    let mut packed = project_relative
        .strip_prefix("assets")
        .map(Path::to_path_buf)
        .map_err(|_| crate::error::AssetBuildError::StartupWorldOutsideAssets {
            path: project_relative.clone(),
        })?;
    if packed.as_os_str().is_empty() {
        return Err(crate::error::AssetBuildError::StartupWorldMissingFileName { path: project_relative }.into());
    }
    packed.set_extension("bin");
    Ok(packed.to_string_lossy().replace('\\', "/"))
}

pub(super) fn validated_startup_world_path(path: &str) -> Result<PathBuf, BuildError> {
    let source = Path::new(path);
    if source.as_os_str().is_empty() {
        return Err(crate::error::AssetBuildError::EmptyStartupWorld.into());
    }
    if source.is_absolute() {
        return Err(crate::error::AssetBuildError::AbsoluteStartupWorld {
            path: source.to_path_buf(),
        }
        .into());
    }
    if source.extension().and_then(|value| value.to_str()) != Some("acacia") {
        return Err(crate::error::AssetBuildError::StartupWorldNotAcacia {
            path: source.to_path_buf(),
        }
        .into());
    }

    let mut normalized = PathBuf::new();
    for component in source.components() {
        match component {
            Component::Normal(value) => normalized.push(value),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(crate::error::AssetBuildError::StartupWorldOutsideProject {
                    path: source.to_path_buf(),
                }
                .into());
            }
        }
    }
    Ok(normalized)
}

fn validate_manifest_software_adapter(policy: SoftwareAdapterPolicy) -> Result<SoftwareAdapterPolicy, BuildError> {
    match policy {
        SoftwareAdapterPolicy::Forbid | SoftwareAdapterPolicy::Require => Ok(policy),
        SoftwareAdapterPolicy::Allow => Err(crate::error::HostBuildError::SoftwareAdapterAllowNotPermitted.into()),
    }
}

/// Flatten the native-plugin dylib map into `(name, path)` pairs sorted by
/// name, so [`acacia_loader::binary_manifest::encode`] emits a deterministic
/// manifest regardless of `HashMap` iteration order.
fn sorted_native_plugins(outputs: &std::collections::HashMap<String, String>) -> Vec<(String, String)> {
    let mut pairs: Vec<(String, String)> = outputs
        .iter()
        .map(|(name, path)| (name.clone(), path.clone()))
        .collect();
    pairs.sort_by(|a, b| a.0.cmp(&b.0));
    pairs
}
