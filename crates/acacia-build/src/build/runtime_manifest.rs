use std::path::{Component, Path, PathBuf};

use acacia_app::SettingsScope;
use acacia_engine_packages::{EnginePackageDomain, package_spec};
use acacia_loader::{
    GraphicsManifest, GraphicsPreference, RendererManifest, RuntimeManifest, SoftwareAdapterPolicy,
};
use acacia_project::manifest::{PersistenceSection, load_persistence_settings};

use crate::build::BuildContext;
use crate::error::BuildError as CliError;

pub(super) fn step_write_runtime_manifest(ctx: &BuildContext) -> Result<(), CliError> {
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
        return Err(CliError::Other(
            "persistence protection requires secret_key_env".to_string(),
        ));
    }

    let manifest = RuntimeManifest {
        engine_identity: ctx.engine_identity.clone(),
        project_name: ctx.manifest.project.name.clone(),
        startup_world,
        startup_node_bin,
        engine_packages: runtime_manifest_engine_packages(ctx),
        project_settings: collect_project_settings_manifest_paths(ctx)?,
        graphics: GraphicsManifest {
            device_preference: graphics_preference_from_name(
                ctx.manifest.graphics.device_preference.as_str(),
            )?,
            software_adapter: software_policy_from_name(
                ctx.manifest.graphics.software_adapter.as_str(),
            )?,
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
fn persistence_protection(
    persistence: &PersistenceSection,
) -> Result<PersistenceProtection, CliError> {
    let encryption = persistence
        .encryption
        .parse::<acacia_storage::PersistenceEncryption>()
        .map_err(|err| CliError::Other(err.to_string()))?;
    let integrity = persistence
        .integrity
        .parse::<acacia_storage::PersistenceIntegrity>()
        .map_err(|err| CliError::Other(err.to_string()))?;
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
fn persistence_protection(
    persistence: &PersistenceSection,
) -> Result<PersistenceProtection, CliError> {
    for (setting, value) in [
        ("encryption", &persistence.encryption),
        ("integrity", &persistence.integrity),
    ] {
        if value != "none" {
            return Err(CliError::Other(format!(
                "persistence {setting} '{value}' needs the acacia-persistence engine package, which this build does not compile"
            )));
        }
    }
    Ok(PersistenceProtection {
        encryption: "none".to_string(),
        integrity: "none".to_string(),
        protected: false,
    })
}

#[cfg(feature = "acacia-rendering")]
fn project_renderers(ctx: &BuildContext) -> Result<RendererManifest, CliError> {
    acacia_render::config::compile_project_renderers(
        &ctx.project_dir,
        &ctx.import_target()?,
        ctx.engine_packages.enabled(),
    )
    .map_err(CliError::Other)
}

/// acacia-build links acacia-render only with the acacia-rendering package. A
/// project it builds then draws with no camera, so it compiles no renderers.
#[cfg(not(feature = "acacia-rendering"))]
fn project_renderers(_ctx: &BuildContext) -> Result<RendererManifest, CliError> {
    Ok(RendererManifest::default())
}

fn runtime_manifest_engine_packages(ctx: &BuildContext) -> Vec<String> {
    ctx.engine_packages
        .enabled()
        .iter()
        .filter(|package| match package_spec(package.as_str()) {
            Some(spec) => !matches!(
                spec.domain,
                EnginePackageDomain::Tooling
                    | EnginePackageDomain::BuildFoundation
                    | EnginePackageDomain::Platform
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
const AUTHORING_CONSUMED_SETTINGS: &[(SettingsScope, &str)] =
    &[(SettingsScope::Player, "persistence.acaciadata")];

fn is_authoring_consumed_settings(scope: SettingsScope, file_name: &str) -> bool {
    AUTHORING_CONSUMED_SETTINGS
        .iter()
        .any(|(consumed_scope, consumed_name)| {
            *consumed_scope == scope && *consumed_name == file_name
        })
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
/// native plugin registers (the build cannot know those package names). The
/// table and the staged directory MUST stay in lockstep with the manifest's
/// `project_settings` list, because web boot fetches exactly the files the
/// manifest names (crates/acacia-runtime/src/web/boot_data.rs), so a file staged
/// but unlisted -- or listed but unstaged -- breaks the web player.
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
    // AudioPlugin registers AudioConfig and is `not(server)` gated
    // (crates/acacia-runtime/src/plugins/base/media.rs). The key is a literal
    // pinned to `acacia_audio::AudioConfig::KEY`, as acacia-build links the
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
    // RenderCorePlugin registers RenderPipelineSettings and is `not(server)`
    // gated (crates/acacia-runtime/src/plugins/base/render_support.rs); every
    // rendering package transitively enables acacia-rendering. The key is a
    // literal pinned to `acacia_render::settings::RenderPipelineSettings::KEY`,
    // as acacia-build links acacia-render only with its package.
    ProviderOwnedSettings {
        key: "render_pipeline",
        client_packages: &["acacia-rendering"],
        server_packages: &[],
    },
    // PhysicsPlugin3D registers PhysicsConfig3D with no server gate, and the
    // package carries its feature in server_runtime_features
    // (crates/acacia-runtime/src/plugins/base/domain.rs). The key is a literal
    // pinned to `acacia_physics3d::PhysicsConfig3D::KEY`.
    ProviderOwnedSettings {
        key: "physics",
        client_packages: &["acacia-physics3d"],
        server_packages: &["acacia-physics3d"],
    },
    // PhysicsPlugin2D registers PhysicsConfig2D with no server gate, and the
    // package carries its feature in server_runtime_features
    // (crates/acacia-runtime/src/plugins/packages/data.rs). The key is a
    // literal pinned to `acacia_physics2d::PhysicsConfig2D::KEY`.
    ProviderOwnedSettings {
        key: "physics2d",
        client_packages: &["acacia-physics2d"],
        server_packages: &["acacia-physics2d"],
    },
    // Both dimension plugins call install_navigation_runtime, which registers
    // NavigationConfig (crates/acacia-navigation/src/runtime.rs). Neither plugin
    // has a server gate (crates/acacia-runtime/src/plugins/base/domain.rs).
    // The key is a literal pinned to `acacia_navigation::config::NavigationConfig::KEY`.
    ProviderOwnedSettings {
        key: "navigation",
        client_packages: &["acacia-navigation2d", "acacia-navigation3d"],
        server_packages: &["acacia-navigation2d", "acacia-navigation3d"],
    },
    // NavigationPlugin3D registers NavigationConfig3D with no server gate, and
    // the package carries its feature in server_runtime_features
    // (crates/acacia-runtime/src/plugins/packages/data.rs). The key is a
    // literal pinned to `acacia_navigation3d::config::NavigationConfig3D::KEY`.
    ProviderOwnedSettings {
        key: "navigation3d",
        client_packages: &["acacia-navigation3d"],
        server_packages: &["acacia-navigation3d"],
    },
    // No `SettingsProvider` exists for terrain in any crate, so no player of
    // either role can decode a terrain settings file.
    ProviderOwnedSettings {
        key: "terrain",
        client_packages: &[],
        server_packages: &[],
    },
];

/// Owning packages for a provider settings key under this build's role.
fn provider_owner_packages<'a>(
    ctx: &BuildContext,
    row: &'a ProviderOwnedSettings,
) -> &'a [&'static str] {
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
fn skipped_settings_provider(
    ctx: &BuildContext,
    file_stem: &str,
) -> Option<&'static ProviderOwnedSettings> {
    let row = PROVIDER_OWNED_SETTINGS
        .iter()
        .find(|row| row.key == file_stem)?;
    if provider_owner_packages(ctx, row)
        .iter()
        .any(|package| ctx.engine_packages.contains(package))
    {
        None
    } else {
        Some(row)
    }
}

pub(super) fn collect_project_settings_manifest_paths(
    ctx: &BuildContext,
) -> Result<Vec<String>, CliError> {
    let mut paths = Vec::new();
    for scope in SettingsScope::RUNTIME {
        let Some(src_dir) = scope
            .directory(&ctx.project_dir, None)
            .filter(|dir| dir.is_dir())
        else {
            continue;
        };
        for entry in std::fs::read_dir(&src_dir)? {
            let entry = entry?;
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            if path.extension().and_then(|e| e.to_str()) != Some("acaciadata") {
                continue;
            }
            if let Some(file_name) = path.file_name().and_then(|name| name.to_str()) {
                if is_authoring_consumed_settings(scope, file_name) {
                    continue;
                }
                if let Some(stem) = path.file_stem().and_then(|stem| stem.to_str())
                    && skipped_settings_provider(ctx, stem).is_some()
                {
                    continue;
                }
                paths.push(format!("settings/{}/{file_name}", scope.directory_name()));
            }
        }
    }
    paths.sort();
    Ok(paths)
}

/// Stage runtime-authoritative project and player settings into the build data
/// directory so the runtime can apply them at boot. User scope is editor-only.
pub(super) fn step_copy_project_settings(ctx: &BuildContext) -> Result<(), CliError> {
    let mut count = 0;
    for scope in SettingsScope::RUNTIME {
        let (Some(src_dir), Some(dst_dir)) = (
            scope.directory(&ctx.project_dir, None),
            scope.directory(&ctx.build_dir.join("data"), None),
        ) else {
            continue;
        };
        if !src_dir.is_dir() {
            continue;
        }
        std::fs::create_dir_all(&dst_dir)?;
        for entry in std::fs::read_dir(&src_dir)? {
            let entry = entry?;
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            if path.extension().and_then(|e| e.to_str()) != Some("acaciadata") {
                continue;
            }
            if let Some(file_name) = path.file_name() {
                let name_str = file_name.to_str();
                if name_str.is_some_and(|name| is_authoring_consumed_settings(scope, name)) {
                    continue;
                }
                if let Some(stem) = path.file_stem().and_then(|stem| stem.to_str())
                    && let Some(row) = skipped_settings_provider(ctx, stem)
                {
                    let scope_name = scope.directory_name();
                    let file = name_str.unwrap_or(stem);
                    let owners = provider_owner_packages(ctx, row);
                    if owners.is_empty() {
                        eprintln!(
                            "  skipping settings/{scope_name}/{file}: no player registers a \
                                 settings provider for '{}'",
                            row.key
                        );
                    } else {
                        eprintln!(
                            "  skipping settings/{scope_name}/{file}: provider '{}' requires \
                                 engine package(s) {} not enabled for this build",
                            row.key,
                            owners.join(", ")
                        );
                    }
                    continue;
                }
                let text = std::fs::read_to_string(&path)?;
                let table = acacia_app::settings::decode_authored_settings_table(text.as_bytes())
                    .map_err(|e| {
                    CliError::Other(format!("failed to parse settings {}: {e}", path.display()))
                })?;
                let bytes =
                    acacia_binary::binary_value::encode(&acacia_binary::Value::Table(table))?;
                std::fs::write(dst_dir.join(file_name), bytes)?;
                count += 1;
            }
        }
    }

    eprintln!("  staged {count} project settings files");
    Ok(())
}

fn packed_node_path_for_startup_world(path: &str) -> Result<String, CliError> {
    let project_relative = validated_startup_world_path(path)?;
    let mut packed = project_relative
        .strip_prefix("assets")
        .map(Path::to_path_buf)
        .map_err(|_| CliError::Other("startup_world must be under assets/".to_string()))?;
    if packed.as_os_str().is_empty() {
        return Err(CliError::Other(
            "startup_world must point to a .acacia file under assets/".to_string(),
        ));
    }
    packed.set_extension("bin");
    Ok(packed.to_string_lossy().replace('\\', "/"))
}

pub(super) fn validated_startup_world_path(path: &str) -> Result<PathBuf, CliError> {
    let source = Path::new(path);
    if source.as_os_str().is_empty() {
        return Err(CliError::Other(
            "startup_world must not be empty".to_string(),
        ));
    }
    if source.is_absolute() {
        return Err(CliError::Other(
            "startup_world must be project-relative".to_string(),
        ));
    }
    if source.extension().and_then(|value| value.to_str()) != Some("acacia") {
        return Err(CliError::Other(
            "startup_world must point to a .acacia node file".to_string(),
        ));
    }

    let mut normalized = PathBuf::new();
    for component in source.components() {
        match component {
            Component::Normal(value) => normalized.push(value),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(CliError::Other(
                    "startup_world must stay inside the project".to_string(),
                ));
            }
        }
    }
    Ok(normalized)
}

fn graphics_preference_from_name(name: &str) -> Result<GraphicsPreference, CliError> {
    match name {
        "auto" => Ok(GraphicsPreference::Auto),
        "performance" => Ok(GraphicsPreference::Performance),
        "efficiency" => Ok(GraphicsPreference::Efficiency),
        other => Err(CliError::Other(format!(
            "unknown graphics preference '{other}' in runtime manifest"
        ))),
    }
}

fn software_policy_from_name(name: &str) -> Result<SoftwareAdapterPolicy, CliError> {
    match name {
        "forbid" => Ok(SoftwareAdapterPolicy::Forbid),
        "require" => Ok(SoftwareAdapterPolicy::Require),
        other => Err(CliError::Other(format!(
            "unknown software adapter policy '{other}' in runtime manifest"
        ))),
    }
}

/// Flatten the native-plugin dylib map into `(name, path)` pairs sorted by
/// name, so [`acacia_loader::binary_manifest::encode`] emits a deterministic
/// manifest regardless of `HashMap` iteration order.
fn sorted_native_plugins(
    outputs: &std::collections::HashMap<String, String>,
) -> Vec<(String, String)> {
    let mut pairs: Vec<(String, String)> = outputs
        .iter()
        .map(|(name, path)| (name.clone(), path.clone()))
        .collect();
    pairs.sort_by(|a, b| a.0.cmp(&b.0));
    pairs
}
