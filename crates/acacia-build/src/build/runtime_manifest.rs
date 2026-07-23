use std::path::{Component, Path, PathBuf};

use acacia_app::{SettingsProvider, SettingsScope};
use acacia_asset::AssetRegistry;
use acacia_binary::Table;
use acacia_core::AssetId;
use acacia_engine_packages::{package_spec, EnginePackageDomain};
use acacia_loader::{GraphicsManifest, GraphicsPreference, RuntimeManifest, SoftwareAdapterPolicy};
use acacia_project::manifest::{load_persistence_settings, load_rendering_2d_settings};
use acacia_render::camera_source::CameraSourceKind;
use acacia_render::config::{
    authored_feature_required_package, compile_authored_renderer, PipelineConfig,
};
use acacia_render::settings::RenderPipelineSettings;

use crate::build::BuildContext;
use crate::error::BuildError as CliError;

pub(super) fn step_write_runtime_manifest(ctx: &BuildContext) -> Result<(), CliError> {
    eprintln!("step 7/14: writing runtime metadata...");

    let data_dir = ctx.build_dir.join("data");
    std::fs::create_dir_all(&data_dir)?;
    let startup_world = ctx.manifest.build.startup_world.clone();
    let startup_node_bin = startup_world
        .as_deref()
        .map(packed_node_path_for_startup_world)
        .transpose()?;
    let persistence = load_persistence_settings(&ctx.project_dir)?;
    let rendering_2d = load_rendering_2d_settings(&ctx.project_dir)?;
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
        isometric_angle: rendering_2d.isometric_angle,
        y_sort_scale: rendering_2d.y_sort_scale,
        max_save_slots: persistence.max_save_slots,
        persistence_encryption: persistence_encryption.as_str().to_string(),
        persistence_integrity: persistence_integrity.as_str().to_string(),
        persistence_secret_key_env,
        embedded_native_plugins: ctx.embedded_native_plugins.clone(),
        native_plugins: sorted_native_plugins(&ctx.native_plugin_outputs),
        renderer_pipeline: compile_project_renderer_payload(ctx)?,
    };
    let bytes = acacia_loader::binary_manifest::encode(&manifest);
    std::fs::write(data_dir.join("runtime.bin"), bytes)?;
    Ok(())
}

/// Compile the project's selected camera renderer into the binary pipeline
/// payload the runtime applies once at boot. Resolves the renderer asset the
/// `render_pipeline` project settings name for this build's camera dimension,
/// then its feature assets, through the project asset registry, and runs the
/// render crate's authoring compiler. Returns `None` when the project authored
/// no renderer for the selected dimension, so a renderer-less build bakes
/// nothing and the runtime keeps its plugin-assembled default pipeline.
fn compile_project_renderer_payload(ctx: &BuildContext) -> Result<Option<Vec<u8>>, CliError> {
    let settings_path = ctx
        .project_dir
        .join("settings/project/render_pipeline.acaciadata");
    if !settings_path.is_file() {
        return Ok(None);
    }
    let settings_table = read_data_table(&settings_path)?;
    let settings = RenderPipelineSettings::from_value_table(&settings_table)
        .map_err(|error| CliError::Other(format!("invalid render_pipeline settings: {error}")))?;

    let source = if build_is_2d_only(ctx) {
        CameraSourceKind::Camera2D
    } else {
        CameraSourceKind::Camera3D
    };
    let renderer_ref = settings.default_renderer_for_source(source).trim();
    if renderer_ref.is_empty() {
        return Ok(None);
    }

    let registry = load_project_registry(&ctx.project_dir)?;
    let renderer_table = resolve_asset_table(&registry, &ctx.project_dir, renderer_ref)?;
    let config = compile_authored_renderer(&renderer_table, |feature_ref| {
        resolve_asset_table(&registry, &ctx.project_dir, feature_ref)
            .map_err(|error| error.to_string())
    })
    .map_err(|error| {
        CliError::Other(format!(
            "failed to compile project renderer '{renderer_ref}': {error}"
        ))
    })?;
    validate_renderer_packages(ctx, &config, renderer_ref)?;
    let payload = config.to_binary().map_err(|error| {
        CliError::Other(format!(
            "failed to encode compiled project renderer: {error}"
        ))
    })?;
    Ok(Some(payload))
}

/// The engine package whose crate hosts the boot-time renderer applier (the
/// scripting-FFI feature builder reached through `acacia-script-cs`). A build
/// that bakes any renderer payload must enable it, or nothing applies the
/// payload at boot.
const SCRIPTING_APPLIER_PACKAGE: &str = "acacia-script-cs";

/// Reject a compiled renderer this build cannot honor at runtime, before its
/// payload is baked into the manifest.
///
/// Every authored feature's concrete `RenderFeature` is implemented by exactly
/// one engine package (the render catalog records which). If the build has not
/// enabled that package, the runtime's boot-time feature builder has no way to
/// construct the feature -- the authored renderer would fail at player startup
/// rather than at build. So catch it here with an actionable message. A build
/// that bakes any renderer at all also needs the scripting package that hosts
/// the applier, since a payload with no applier is silently inert.
fn validate_renderer_packages(
    ctx: &BuildContext,
    config: &PipelineConfig,
    renderer_ref: &str,
) -> Result<(), CliError> {
    for feature in &config.features {
        let Some(required) = authored_feature_required_package(&feature.id) else {
            continue;
        };
        if !ctx.engine_packages.contains(required) {
            return Err(CliError::Other(format!(
                "project renderer '{renderer_ref}' authors feature '{feature_id}', whose \
                 implementation ships in the '{required}' engine package, but this build does \
                 not enable it. Either add the '{required}' package to the build, or remove \
                 '{feature_id}' from the authored renderer.",
                feature_id = feature.id,
            )));
        }
    }
    if !ctx.engine_packages.contains(SCRIPTING_APPLIER_PACKAGE) {
        return Err(CliError::Other(format!(
            "project renderer '{renderer_ref}' bakes a renderer pipeline, but this build does \
             not enable the '{SCRIPTING_APPLIER_PACKAGE}' engine package that hosts the \
             boot-time renderer applier, so the payload would never be applied. Either add the \
             '{SCRIPTING_APPLIER_PACKAGE}' package to the build, or remove the authored renderer \
             selection."
        )));
    }
    Ok(())
}

/// A build is 2D-only -- and therefore selects the Camera2D renderer -- when it
/// enables the 2D render package without the 3D one. This mirrors the runtime's
/// `RuntimeConfig::is_2d_only` so build-time renderer selection matches the
/// pipeline the player assembles.
fn build_is_2d_only(ctx: &BuildContext) -> bool {
    let enabled = ctx.engine_packages.enabled();
    let has = |id: &str| enabled.iter().any(|package| package == id);
    has("acacia-render2d") && !has("acacia-render3d")
}

fn load_project_registry(project_dir: &Path) -> Result<AssetRegistry, CliError> {
    let registry_path = project_dir.join("assets.registry");
    if !registry_path.exists() {
        return Ok(AssetRegistry::new());
    }
    let contents = std::fs::read_to_string(&registry_path)?;
    AssetRegistry::from_toml(&contents)
        .map_err(|error| CliError::Other(format!("failed to load asset registry: {error}")))
}

/// Resolve an asset reference (an asset-id string) through the project registry
/// to its `.acaciadata` file and parse it into a binary value table for the
/// renderer compiler.
fn resolve_asset_table(
    registry: &AssetRegistry,
    project_dir: &Path,
    reference: &str,
) -> Result<Table, CliError> {
    let id = reference.parse::<AssetId>().map_err(|_| {
        CliError::Other(format!(
            "renderer asset reference '{reference}' is not a valid asset id"
        ))
    })?;
    let entry = registry.lookup(id).ok_or_else(|| {
        CliError::Other(format!(
            "renderer asset '{reference}' is not registered in assets.registry"
        ))
    })?;
    read_data_table(&project_dir.join(&entry.path))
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

/// Authored settings files the build pipeline itself consumes: `persistence`
/// and `rendering_2d` bake into `runtime.bin` fields, `sort_layers` and `tags`
/// bake into asset and world data at import, and `terrain` is scaffold-seeded
/// with no reader yet. None of them has a runtime `SettingsProvider`, and the
/// player's settings loader rejects any staged key without a provider, so
/// staging them would fail every boot.
const AUTHORING_CONSUMED_SETTINGS: &[(SettingsScope, &str)] = &[
    (SettingsScope::Player, "persistence.acaciadata"),
    (SettingsScope::Project, "rendering_2d.acaciadata"),
    (SettingsScope::Project, "sort_layers.acaciadata"),
    (SettingsScope::Project, "tags.acaciadata"),
    (SettingsScope::Project, "terrain.acaciadata"),
];

fn is_authoring_consumed_settings(scope: SettingsScope, file_name: &str) -> bool {
    AUTHORING_CONSUMED_SETTINGS
        .iter()
        .any(|(consumed_scope, consumed_name)| {
            *consumed_scope == scope && *consumed_name == file_name
        })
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
    eprintln!("step 8/14: staging project settings...");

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
                if file_name
                    .to_str()
                    .is_some_and(|name| is_authoring_consumed_settings(scope, name))
                {
                    continue;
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
