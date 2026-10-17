use std::path::{Component, Path, PathBuf};

use acacia_app::{SettingsProvider, SettingsScope};
use acacia_asset::{AssetRegistry, ProjectImportStore};
use acacia_audio::AudioConfig;
use acacia_binary::Table;
use acacia_core::AssetId;
use acacia_engine_packages::{package_spec, EnginePackageDomain};
use acacia_loader::{
    BakedRenderer, GraphicsManifest, GraphicsPreference, RendererManifest, RuntimeManifest,
    SoftwareAdapterPolicy,
};
use acacia_navigation_core::NavigationConfig;
use acacia_physics2d::PhysicsConfig2D;
use acacia_physics3d::PhysicsConfig3D;
use acacia_project::manifest::load_persistence_settings;
use acacia_render::camera_source::CameraSourceKind;
use acacia_render::config::{
    authored_feature_required_package, compile_authored_renderer, PipelineConfig,
};
use acacia_render::settings::RenderPipelineSettings;
use acacia_render::{Renderer2DId, Renderer3DId};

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
    let persistence_encryption = persistence
        .encryption
        .parse::<acacia_storage::PersistenceEncryption>()
        .map_err(|err| CliError::Other(err.to_string()))?;
    let persistence_integrity = persistence
        .integrity
        .parse::<acacia_storage::PersistenceIntegrity>()
        .map_err(|err| CliError::Other(err.to_string()))?;
    let persistence_secret_key_env = persistence
        .secret_key_env
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    if (persistence_encryption != acacia_storage::PersistenceEncryption::None
        || persistence_integrity != acacia_storage::PersistenceIntegrity::None)
        && persistence_secret_key_env.is_none()
    {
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
        persistence_encryption: persistence_encryption.as_str().to_string(),
        persistence_integrity: persistence_integrity.as_str().to_string(),
        persistence_secret_key_env,
        embedded_native_plugins: ctx.embedded_native_plugins.clone(),
        native_plugins: sorted_native_plugins(&ctx.native_plugin_outputs),
        renderers: compile_project_renderers(ctx)?,
    };
    let bytes = acacia_loader::binary_manifest::encode(&manifest);
    std::fs::write(data_dir.join("runtime.bin"), bytes)?;
    Ok(())
}

/// Compile every camera renderer this build can draw with into the binary
/// pipeline payloads the runtime selects per camera. A camera may name any
/// renderer the project registers, from its scene or from a script, so each
/// registered renderer of a camera kind the build draws is baked, together
/// with the kind's default from the `render_pipeline` project settings. Each
/// renderer and its feature assets resolve through the project asset registry
/// and go through the render crate's authoring compiler. A kind with no
/// default bakes none, and the runtime keeps its plugin-assembled default
/// pipeline for it.
fn compile_project_renderers(ctx: &BuildContext) -> Result<RendererManifest, CliError> {
    let settings_path = ctx
        .project_dir
        .join("settings/project/render_pipeline.acaciadata");
    let settings = if settings_path.is_file() {
        let settings_table = read_data_table(&settings_path)?;
        RenderPipelineSettings::from_value_table(&settings_table).map_err(|error| {
            CliError::Other(format!("invalid render_pipeline settings: {error}"))
        })?
    } else {
        RenderPipelineSettings::default()
    };
    let store = ProjectImportStore::open(&ctx.project_dir).map_err(|error| {
        CliError::Other(format!("failed to load project import store: {error}"))
    })?;

    let mut manifest = RendererManifest::default();
    let mut ids = Vec::new();
    for source in [CameraSourceKind::Camera3D, CameraSourceKind::Camera2D] {
        if !build_draws(ctx, source) {
            continue;
        }
        let asset_type = match source {
            CameraSourceKind::Camera3D => Renderer3DId::ASSET_TYPE,
            CameraSourceKind::Camera2D => Renderer2DId::ASSET_TYPE,
        };
        ids.extend(
            store
                .registry()
                .all_entries()
                .iter()
                .filter(|entry| short_type_name(entry.type_name()) == asset_type)
                .map(|entry| entry.id()),
        );
        let default = settings.default_renderer_for_source(source).trim();
        if default.is_empty() {
            continue;
        }
        let default = parse_asset_reference(default)?;
        ids.push(default);
        match source {
            CameraSourceKind::Camera3D => manifest.default_camera3d = Some(default),
            CameraSourceKind::Camera2D => manifest.default_camera2d = Some(default),
        }
    }
    ids.sort_by_key(|id| id.uuid());
    ids.dedup();
    if ids.is_empty() {
        return Ok(manifest);
    }

    let target = ctx.import_target()?;
    if store.manifest(&target).is_none() {
        return Err(CliError::Other(format!(
            "project import store has no manifest for target '{}'",
            target.cache_key()
        )));
    }
    for id in ids {
        let pipeline = compile_project_renderer(ctx, store.registry(), id)?;
        manifest.renderers.push(BakedRenderer { id, pipeline });
    }
    Ok(manifest)
}

/// Compile renderer `id` and its feature assets to a binary pipeline payload.
fn compile_project_renderer(
    ctx: &BuildContext,
    registry: &AssetRegistry,
    id: AssetId,
) -> Result<Vec<u8>, CliError> {
    let renderer_table = registered_asset_table(registry, &ctx.project_dir, id)?;
    let config = compile_authored_renderer(&renderer_table, |feature_ref| {
        parse_asset_reference(feature_ref)
            .and_then(|feature| registered_asset_table(registry, &ctx.project_dir, feature))
            .map_err(|error| error.to_string())
    })
    .map_err(|error| {
        CliError::Other(format!(
            "failed to compile project renderer '{id}': {error}"
        ))
    })?;
    validate_renderer_packages(ctx, &config, id)?;
    config.to_binary().map_err(|error| {
        CliError::Other(format!(
            "failed to encode compiled project renderer '{id}': {error}"
        ))
    })
}

/// Reject a compiled renderer this build cannot honor at runtime, before its
/// payload is baked into the manifest.
///
/// Every authored feature's concrete `RenderFeature` is implemented by exactly
/// one engine package (the render catalog records which). If the build has not
/// enabled that package, the runtime's boot-time feature builder has no way to
/// construct the feature -- the authored renderer would fail at player startup
/// rather than at build. So catch it here with an actionable message.
fn validate_renderer_packages(
    ctx: &BuildContext,
    config: &PipelineConfig,
    renderer: AssetId,
) -> Result<(), CliError> {
    for feature in &config.features {
        let Some(required) = authored_feature_required_package(&feature.id) else {
            continue;
        };
        if !ctx.engine_packages.contains(required) {
            return Err(CliError::Other(format!(
                "project renderer '{renderer}' authors feature '{feature_id}', whose \
                 implementation ships in the '{required}' engine package, but this build does \
                 not enable it. Either add the '{required}' package to the build, or remove \
                 '{feature_id}' from the authored renderer.",
                feature_id = feature.id,
            )));
        }
    }
    Ok(())
}

/// Whether a build draws cameras of kind `source`: Camera2D when it enables the
/// 2D render package, Camera3D unless it enables that package without the 3D
/// one. This mirrors the runtime's `RuntimeConfig::is_2d_only`, so the
/// renderers baked match the pipelines the player assembles.
fn build_draws(ctx: &BuildContext, source: CameraSourceKind) -> bool {
    let enabled = ctx.engine_packages.enabled();
    let has = |id: &str| enabled.iter().any(|package| package == id);
    match source {
        CameraSourceKind::Camera2D => has("acacia-rendering2d"),
        CameraSourceKind::Camera3D => has("acacia-rendering3d") || !has("acacia-rendering2d"),
    }
}

/// A registry type name without the managed namespace authored data may carry.
fn short_type_name(type_name: &str) -> &str {
    type_name
        .strip_prefix("Acacia.Engine.")
        .unwrap_or(type_name)
}

fn parse_asset_reference(reference: &str) -> Result<AssetId, CliError> {
    reference.parse::<AssetId>().map_err(|_| {
        CliError::Other(format!(
            "renderer asset reference '{reference}' is not a valid asset id"
        ))
    })
}

/// Resolve an asset through the project registry to its `.acaciadata` file and
/// parse it into a binary value table for the renderer compiler.
fn registered_asset_table(
    registry: &AssetRegistry,
    project_dir: &Path,
    id: AssetId,
) -> Result<Table, CliError> {
    let entry = registry.lookup(id).ok_or_else(|| {
        CliError::Other(format!(
            "renderer asset '{id}' is not registered in the project import registry"
        ))
    })?;
    read_data_table(&project_dir.join(entry.path()))
}

fn read_data_table(path: &Path) -> Result<Table, CliError> {
    let text = std::fs::read_to_string(path)?;
    toml::from_str(&text)
        .map_err(|error| CliError::Other(format!("failed to parse {}: {error}", path.display())))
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
struct ProviderOwnedSettings {
    /// The settings file stem, equal to the provider's `SettingsProvider::KEY`.
    key: &'static str,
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
const PROVIDER_OWNED_SETTINGS: &[ProviderOwnedSettings] = &[
    // InputPlugin registers InputSettings and is `not(feature = "server")`
    // gated, so only client builds carry the provider
    // (crates/acacia-runtime/src/plugins/base/domain.rs). acacia-build does not
    // link acacia-input, so the key is a literal; the source of truth for its
    // value is `acacia_input::InputSettings::KEY`.
    ProviderOwnedSettings {
        key: "input",
        client_packages: &["acacia-input"],
        server_packages: &[],
    },
    // AudioPlugin registers AudioConfig and is `not(server)` gated
    // (crates/acacia-runtime/src/plugins/base/media.rs).
    ProviderOwnedSettings {
        key: <AudioConfig as SettingsProvider>::KEY,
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
    // rendering package transitively enables acacia-rendering.
    ProviderOwnedSettings {
        key: <RenderPipelineSettings as SettingsProvider>::KEY,
        client_packages: &["acacia-rendering"],
        server_packages: &[],
    },
    // PhysicsPlugin3D registers PhysicsConfig3D with no server gate, and the
    // package carries its feature in server_runtime_features
    // (crates/acacia-runtime/src/plugins/base/domain.rs).
    ProviderOwnedSettings {
        key: <PhysicsConfig3D as SettingsProvider>::KEY,
        client_packages: &["acacia-physics3d"],
        server_packages: &["acacia-physics3d"],
    },
    // PhysicsPlugin2D registers PhysicsConfig2D with no server gate, and the
    // package carries its feature in server_runtime_features
    // (crates/acacia-runtime/src/plugins/packages/data.rs).
    ProviderOwnedSettings {
        key: <PhysicsConfig2D as SettingsProvider>::KEY,
        client_packages: &["acacia-physics2d"],
        server_packages: &["acacia-physics2d"],
    },
    // The dimension navigation plugins register NavigationConfig only in editor
    // apps (crates/acacia-editor-manifest/src/lib.rs); no player registers it,
    // so a built player of either role could never decode a navigation settings file.
    ProviderOwnedSettings {
        key: <NavigationConfig as SettingsProvider>::KEY,
        client_packages: &[],
        server_packages: &[],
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

fn collect_project_settings_manifest_paths(ctx: &BuildContext) -> Result<Vec<String>, CliError> {
    let mut paths = Vec::new();
    for scope in SettingsScope::RUNTIME {
        let src_dir = scope.directory(&ctx.project_dir);
        if !src_dir.is_dir() {
            continue;
        }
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
                if let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) {
                    if skipped_settings_provider(ctx, stem).is_some() {
                        continue;
                    }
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
        let src_dir = scope.directory(&ctx.project_dir);
        if !src_dir.is_dir() {
            continue;
        }
        let dst_dir = scope.directory(&ctx.build_dir.join("data"));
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
                if let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) {
                    if let Some(row) = skipped_settings_provider(ctx, stem) {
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
                }
                let text = std::fs::read_to_string(&path)?;
                let table: acacia_binary::Table = toml::from_str(&text).map_err(|e| {
                    CliError::Other(format!("failed to parse settings {}: {e}", path.display()))
                })?;
                let bytes =
                    acacia_binary::binary_value::encode(&acacia_binary::Value::Table(table));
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
