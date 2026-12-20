use std::path::{Component, Path, PathBuf};

use acacia_app::SettingsScope;
use acacia_core::SoftwareAdapterPolicy;
use acacia_engine_packages::{EnginePackageDomain, catalog, package_spec};
use acacia_loader::{GraphicsManifest, RendererManifest, RuntimeManifest};
use acacia_project::manifest::{PersistenceSection, load_persistence_settings};

use super::runtime::engine_package_runs_in_role;
use crate::build::BuildContext;
use crate::error::BuildError;

/// Write `runtime.bin` and return the renderers it bakes, with a warning for
/// each feature of theirs a WebGPU device cannot draw.
pub(super) fn step_write_runtime_manifest(ctx: &BuildContext) -> Result<(RendererManifest, Vec<String>), BuildError> {
    #[cfg(feature = "acacia-rendering")]
    {
        let registry = render_features(ctx);
        step_write_runtime_manifest_with_registry(ctx, &registry)
    }
    #[cfg(not(feature = "acacia-rendering"))]
    {
        write_runtime_manifest(ctx, RendererManifest::default(), Vec::new())
    }
}

#[cfg(feature = "acacia-rendering")]
pub(super) fn step_write_runtime_manifest_with_registry(
    ctx: &BuildContext,
    registry: &acacia_render::config::RenderFeatureConstructorRegistry,
) -> Result<(RendererManifest, Vec<String>), BuildError> {
    let (renderers, warnings) = project_renderers(ctx, registry)?;
    write_runtime_manifest(ctx, renderers, warnings)
}

fn write_runtime_manifest(
    ctx: &BuildContext,
    renderers: RendererManifest,
    warnings: Vec<String>,
) -> Result<(RendererManifest, Vec<String>), BuildError> {
    let data_dir = ctx.paths.data_dir();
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
        renderers,
    };
    let bytes = acacia_loader::binary_manifest::encode(&manifest)?;
    std::fs::write(data_dir.join("runtime.bin"), bytes)?;
    Ok((manifest.renderers, warnings))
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

/// The project's renderers, with a warning for each feature of theirs a
/// WebGPU device cannot draw: the device a player on any target may draw
/// with. A build fails only when a renderer would lose a feature its
/// rendering path cannot draw without.
#[cfg(feature = "acacia-rendering")]
fn project_renderers(
    ctx: &BuildContext,
    registry: &acacia_render::config::RenderFeatureConstructorRegistry,
) -> Result<(RendererManifest, Vec<String>), BuildError> {
    let renderers =
        acacia_render::config::compile_project_renderers(&ctx.project_dir, &ctx.import_target()?, registry)?;
    let warnings = acacia_render::config::check_renderers_on_webgpu(&renderers, registry)?
        .into_iter()
        .map(|diagnostic| format!("{}: {diagnostic}", ctx.target.as_str()))
        .collect();
    Ok((renderers, warnings))
}

/// The render features the player's packages register, each with its
/// descriptor, as their plugins register them in the player: the features a
/// renderer the build bakes can name.
#[cfg(feature = "acacia-rendering")]
pub(super) fn render_features(ctx: &BuildContext) -> acacia_render::config::RenderFeatureConstructorRegistry {
    let mut registry = acacia_render::config::RenderFeatureConstructorRegistry::new();
    #[cfg(feature = "acacia-post")]
    if ctx.runtime_includes("acacia-post") {
        acacia_post::register_authored_feature_constructors(&mut registry);
    }
    #[cfg(feature = "acacia-rendering3d")]
    if ctx.runtime_includes("acacia-rendering3d") {
        acacia_material::register_authored_feature_constructors(&mut registry);
    }
    #[cfg(feature = "acacia-rendering2d")]
    if ctx.runtime_includes("acacia-rendering2d") {
        acacia_render2d::register_authored_feature_constructors(&mut registry);
    }
    #[cfg(feature = "acacia-ui")]
    if ctx.runtime_includes("acacia-ui") {
        acacia_ui_paint::register_authored_feature_constructors(&mut registry);
    }
    registry
}

/// The engine packages `runtime.bin` lists, which the player installs the
/// plugins of: the role's runtime package set, so a dedicated server lists no
/// client-only package, without the tooling, build-foundation and platform
/// packages no player runs.
fn runtime_manifest_engine_packages(ctx: &BuildContext) -> Vec<String> {
    ctx.runtime_packages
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
/// [`declaring_packages`].
const AUTHORING_CONSUMED_SETTINGS: &[(SettingsScope, &str)] = &[(SettingsScope::Player, "persistence.acaciadata")];

fn is_authoring_consumed_settings(scope: SettingsScope, file_name: &str) -> bool {
    AUTHORING_CONSUMED_SETTINGS
        .iter()
        .any(|(consumed_scope, consumed_name)| *consumed_scope == scope && *consumed_name == file_name)
}

/// The engine packages whose catalog `settings_providers` list the settings
/// file stem `key`: the packages whose runtime plugins register its
/// `SettingsProvider`.
///
/// A staged settings file is matched to its provider at boot by file stem; when
/// a build compiles out every package that declares the provider, the runtime
/// `SettingsRegistry` has no provider for that stem and the player hard-fails.
/// So a declared key is staged only when a declaring package is in this
/// build's role package set (`BuildContext::runtime_includes`); otherwise it is
/// skipped with a warning. A package whose plugin registers the provider only
/// outside the server (`not(feature = "server")`) has no
/// `server_runtime_features` in the catalog, so it is never in a server's set.
///
/// Keys no package declares stage unconditionally: the core player and layers
/// settings whose providers every player registers, plus any key a project's own
/// native plugin registers (the build cannot know those package names).
pub(super) fn declaring_packages(key: &str) -> impl Iterator<Item = &'static str> {
    catalog()
        .iter()
        .filter(move |spec| spec.settings_providers.contains(&key))
        .map(|spec| spec.id)
}

/// The packages that would register a provider in a product of this build's
/// role, if enabled. Empty means no player of the role registers it.
fn provider_owner_packages(ctx: &BuildContext, key: &str) -> Vec<&'static str> {
    declaring_packages(key)
        .filter(|package| engine_package_runs_in_role(package, ctx.role))
        .collect()
}

/// Whether the settings file the target player could not decode is declared by
/// a package and no declaring package is in this build's role package set.
/// `false` means the file stages normally.
fn is_skipped_settings_provider(ctx: &BuildContext, key: &str) -> bool {
    let mut declaring = declaring_packages(key).peekable();
    declaring.peek().is_some() && !declaring.any(|package| ctx.runtime_includes(package))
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
    key: String,
    owners: Vec<&'static str>,
}

impl SkippedSettingsFile {
    /// What staging prints for the file: the packages that would register its
    /// provider in this role's product, or that none would.
    fn notice(&self) -> String {
        let scope_name = self.scope.directory_name();
        let file = &self.file_name;
        if self.owners.is_empty() {
            format!(
                "skipping settings/{scope_name}/{file}: no player registers a settings provider for '{}'",
                self.key
            )
        } else {
            format!(
                "skipping settings/{scope_name}/{file}: provider '{}' requires engine package(s) {} \
                 not enabled for this build",
                self.key,
                self.owners.join(", ")
            )
        }
    }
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

    /// What staging prints for each file it leaves out, in selection order.
    pub(super) fn skipped_notices(&self) -> Vec<String> {
        self.skipped.iter().map(SkippedSettingsFile::notice).collect()
    }

    /// Whether `settings/<scope>/<file>` is selected. Input validation, built
    /// only with the input package, is the one reader that asks by path.
    #[cfg(feature = "acacia-input")]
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
                && is_skipped_settings_provider(ctx, stem)
            {
                selection.skipped.push(SkippedSettingsFile {
                    scope,
                    file_name,
                    key: stem.to_string(),
                    owners: provider_owner_packages(ctx, stem),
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
        if let Some(dst_dir) = scope.directory(&ctx.paths.data_dir(), None) {
            std::fs::create_dir_all(dst_dir)?;
        }
    }
    for notice in selection.skipped_notices() {
        eprintln!("  {notice}");
    }
    for file in &selection.files {
        let (Some(src_dir), Some(dst_dir)) = (
            file.scope.directory(&ctx.project_dir, None),
            file.scope.directory(&ctx.paths.data_dir(), None),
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
