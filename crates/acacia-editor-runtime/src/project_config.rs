use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use acacia_app::App;
use acacia_app::settings::SettingsFile;
use acacia_asset::RuntimeRole;
use acacia_editor_play::PlayError;
use acacia_engine_packages::{
    ResolvedEnginePackages, RoleAssetType, RoleAssetTypes, engine_package_runs_in_role, engine_packages_for_role,
    engine_packages_read_settings,
};
use acacia_paths::AcaciaPaths;
use acacia_project::bundle_staging::{host_platform_token, stage_editor_play_native_payload};
use acacia_project::manifest::{ManifestError, ProjectManifest};
use acacia_project::native_plugins::{
    PrebuiltNativePlugin, ResolvedNativePlugin, TARGET_TRIPLE, prebuilt_native_plugins,
    resolve_native_plugins_for_target,
};
use acacia_runtime::{OffscreenScreen, PlayerComposition, PlayerGraphics, PlayerOutput};

use super::failed_loads::ServedImports;
use super::presenter::{self, PlayAdapter, PlayPresenter};
use acacia_scripting_ffi::ffi::application::editor_play_native_payload_dir;

/// Where an editor script build puts what a session of `role` loads.
pub(super) fn scripts_dir(project_root: &Path, role: RuntimeRole) -> PathBuf {
    match role {
        RuntimeRole::Client => acacia_paths::editor_scripts_native_dir(project_root),
        RuntimeRole::Server => acacia_paths::editor_server_scripts_native_dir(project_root),
    }
}

/// Whether a built managed script assembly is present to load.
pub(super) fn scripts_dir_has_runtime_config(dir: &Path) -> bool {
    std::fs::read_dir(dir)
        .map(|entries| {
            entries.flatten().any(|entry| {
                entry
                    .file_name()
                    .to_str()
                    .is_some_and(|name| name.ends_with(".runtimeconfig.json"))
            })
        })
        .unwrap_or(false)
}

/// Load a project manifest for editor play, treating missing manifests as empty
/// package declarations for tests and scratch projects.
fn load_manifest(project_root: &Path, context: &str) -> Result<ProjectManifest, PlayError> {
    let manifest = match ProjectManifest::load(project_root) {
        Ok(manifest) => manifest,
        Err(ManifestError::NotFound(_)) => ProjectManifest::default(),
        Err(err) => {
            return Err(PlayError::backend(format!(
                "failed to load project manifest for {context}: {err}"
            )));
        }
    };
    Ok(manifest)
}

/// The project's name, which titles the game's window.
pub(super) fn project_name(project_root: &Path) -> Result<String, PlayError> {
    Ok(load_manifest(project_root, "the game's window")?.project.name)
}

/// `[launch]` of the project: the launch values of a game that is given none.
pub(super) fn launch_defaults(project_root: &Path) -> Result<BTreeMap<String, String>, PlayError> {
    Ok(load_manifest(project_root, "the game's launch values")?.launch)
}

/// The engine packages the project enables and every package they require, as
/// a build of the project resolves them.
fn project_packages(project_root: &Path) -> Result<ResolvedEnginePackages, PlayError> {
    load_manifest(project_root, "the game's packages")?
        .resolve_engine_packages()
        .map_err(|error| PlayError::backend(format!("failed to resolve the game's packages: {error}")))
}

/// The engine packages the project's game of `role` runs: those it enables
/// and every package they require, without the ones only the other role runs.
pub(super) fn engine_packages(project_root: &Path, role: RuntimeRole) -> Result<Vec<String>, PlayError> {
    Ok(engine_packages_for_role(
        &project_packages(project_root)?,
        role.is_server(),
    ))
}

/// Load the project's authored engine settings into the game of `role`,
/// deferring project-scope files without an engine provider until scripts
/// register their claims.
pub(super) fn load_settings(
    app: &mut App,
    project_root: &Path,
    role: RuntimeRole,
) -> Result<Vec<SettingsFile>, PlayError> {
    let running = engine_packages(project_root, role)?;
    acacia_app::load_authored_runtime_settings(
        &mut app.world,
        project_root,
        |key| engine_packages_read_settings(&running, key),
        acacia_app::UnownedProjectSettings::Defer,
    )
    .map_err(|report| PlayError::backend(format!("failed to load settings: {}", report.summary())))
}

/// Load the project's authored engine settings for a script-less preview
/// (offscreen render), leaving out project-scope files no engine provider
/// owns while still refusing unowned player-scope files and malformed engine
/// settings.
pub(super) fn load_preview_settings(
    app: &mut App,
    project_root: &Path,
    role: RuntimeRole,
) -> Result<Vec<SettingsFile>, PlayError> {
    let running = engine_packages(project_root, role)?;
    acacia_app::load_authored_runtime_settings(
        &mut app.world,
        project_root,
        |key| engine_packages_read_settings(&running, key),
        acacia_app::UnownedProjectSettings::Skip,
    )
    .map_err(|report| PlayError::backend(format!("failed to load settings: {}", report.summary())))
}

pub(super) fn configure_fixed_timestep(app: &mut App, project_root: &Path) -> Result<(), PlayError> {
    let manifest = load_manifest(project_root, "the play-mode clock")?;
    let packages = manifest
        .resolve_engine_packages()
        .map_err(|error| PlayError::backend(format!("failed to resolve play-mode clock packages: {error}")))?;
    acacia_runtime::configure_fixed_timestep(app, packages.enabled())
        .map_err(|error| PlayError::backend(error.to_string()))
}

/// Have every later [`mount_project_imports`] leave out the dependencies that
/// a build of the project for `role` leaves out of its catalog, and answer
/// direct requests for asset types outside `role` with `NotFound`.
pub(super) fn drop_role_dependencies(app: &mut App, project_root: &Path, role: RuntimeRole) -> Result<(), PlayError> {
    let types = std::sync::Arc::new(RoleAssetTypes::new(&project_packages(project_root)?, role.is_server()));
    let mut server = app.world.resource_mut::<acacia_loader::AssetServer>();
    let dependency_types = std::sync::Arc::clone(&types);
    server.set_dropped_dependencies(move |asset, dependency| dependency_types.drops_dependency(asset, dependency));
    server.set_dropped_asset_types(move |type_name| types.classify(type_name) == RoleAssetType::OutsideRole);
    Ok(())
}

/// Serve the project's imported assets to `app`, which already carries an
/// asset server, from the import store the editor writes, and keep the
/// generation served as the world's [`ServedImports`]. `presenter` is the one
/// that draws the app, if any, and takes the project's shaders with them.
pub(super) fn mount_project_imports(
    app: &mut App,
    project_root: &Path,
    presenter: Option<&dyn PlayPresenter>,
) -> Result<(), PlayError> {
    let store = std::sync::Arc::new(
        acacia_asset::ProjectImportStore::open(project_root)
            .map_err(|error| PlayError::backend(format!("failed to open Play imports: {error}")))?,
    );
    let target = acacia_asset::ImportTarget::editor();
    acacia_loader::development::mount_project_imports(
        &mut app.world.resource_mut::<acacia_loader::AssetServer>(),
        store.clone(),
        target.clone(),
    )
    .map_err(|error| PlayError::backend(format!("failed to mount imported Play assets: {error}")))?;
    if let Some(presenter) = presenter {
        presenter.sync_project_shaders(&mut app.world, &store, &target)?;
    }
    app.world.insert_resource(ServedImports(store));
    Ok(())
}

/// Mirror the project's `[bundle]` declarations into the editor-play native
/// payload directory before the play world boots.
///
/// A packaged player finds its declared dylibs and resources inside its own app
/// bundle. Under editor play the process is the editor, which has no such
/// bundle, so the same files are staged into the project's editor state
/// directory and `Application.NativeLibraryDirectory` points there instead.
/// Without this a script that loads a native library works in the shipped game
/// and fails on Play.
pub(super) fn stage_native_payload(project_root: &Path, user_paths: &AcaciaPaths) -> Result<(), PlayError> {
    let manifest = load_manifest(project_root, "the play-mode native payload")?;
    let payload_dir = editor_play_native_payload_dir(user_paths, project_root);
    let platform = host_platform_token();
    let effective_bundle = acacia_project::native_build::bundle_with_native_build_outputs(
        &manifest.bundle,
        &manifest.build.native,
        platform,
        "dev",
    );
    stage_editor_play_native_payload(project_root, &effective_bundle, platform, &payload_dir).map_err(|error| {
        PlayError::backend(format!(
            "failed to stage the play-mode native payload into {}: {error}",
            payload_dir.display()
        ))
    })
}

/// The engine packages a session of `role` runs: those the project enables and
/// every package they require, without the ones a build for that role ships
/// without. A host linking `linked_packages` that lacks one refuses to play
/// the project, naming the package.
pub(super) fn linked_engine_packages(
    project_root: &Path,
    role: RuntimeRole,
    linked_packages: &[&str],
) -> Result<Vec<String>, PlayError> {
    let manifest = load_manifest(project_root, "play mode")?;
    let packages = manifest
        .resolve_engine_packages()
        .map_err(|err| PlayError::backend(format!("failed to resolve engine packages for play mode: {err}")))?;
    let running = engine_packages_for_role(&packages, role.is_server());
    let unlinked = match role {
        // The packages the project names are the ones a client host links by
        // feature; a package they require is linked whenever they are, so only
        // the roots are checked against what the host reports.
        RuntimeRole::Client => first_unlinked_package(
            linked_packages,
            packages
                .requested()
                .iter()
                .map(String::as_str)
                .filter(|package| engine_package_runs_in_role(package, false)),
        ),
        RuntimeRole::Server => first_unlinked_server_package(linked_packages, &running),
    };
    if let Some(package) = unlinked {
        return Err(PlayError::backend(format!(
            "engine package `{package}` is not linked into this Play host"
        )));
    }
    Ok(running)
}

/// Apply runtime packages declared by the source project manifest before
/// loading the authored world. This mirrors `acacia build`'s explicit
/// `[engine.packages]` model for editor play: a session of `role` leaves out
/// the packages a build for that role ships without.
pub(super) fn apply_engine_packages(
    app: &mut App,
    project_root: &Path,
    screen: OffscreenScreen,
    adapter: PlayAdapter,
    role: RuntimeRole,
    linked_packages: &[&str],
) -> Result<(), PlayError> {
    let running = linked_engine_packages(project_root, role, linked_packages)?;
    let graphics = if running.iter().any(|package| package == "acacia-rendering") {
        presenter::install_device(app, project_root, adapter)?
    } else {
        PlayerGraphics::Open
    };
    PlayerComposition::new(running, Default::default(), PlayerOutput::Offscreen(screen))
        .add_plugins(app, graphics)
        .map_err(|error| PlayError::backend(error.to_string()))
}

/// The packages this crate links into a Play host through the runtime's
/// features, with `presentation`.
const RUNTIME_PACKAGES: &[&str] = &[
    #[cfg(feature = "presentation")]
    "acacia-input",
    #[cfg(feature = "presentation")]
    "acacia-rendering",
    #[cfg(feature = "presentation")]
    "acacia-ui",
    #[cfg(feature = "presentation")]
    "acacia-window",
];

/// The first package of `requested` with play child features that neither
/// this crate nor the host linking `linked_packages` links.
pub(super) fn first_unlinked_package<'a>(
    linked_packages: &[&str],
    requested: impl IntoIterator<Item = &'a str>,
) -> Option<String> {
    let linked = RUNTIME_PACKAGES
        .iter()
        .chain(linked_packages)
        .copied()
        .collect::<Vec<_>>()
        .join(",");
    acacia_engine_packages::first_uncompiled_package(
        acacia_engine_packages::CargoFeatureContext::PlayChild,
        &linked,
        requested,
    )
    .map(|missing| missing.package)
}

/// The first of `running`, the packages a server session runs, with runtime
/// features for a dedicated server that the host linking `linked_packages`
/// does not link. A server image links those features itself and lists every
/// package it runs, also the ones another package requires.
fn first_unlinked_server_package(linked_packages: &[&str], running: &[String]) -> Option<String> {
    running
        .iter()
        .find(|package| {
            !acacia_engine_packages::server_runtime_cargo_features_for_package(package).is_empty()
                && !linked_packages.contains(&package.as_str())
        })
        .cloned()
}

/// Start the packages a session of `role` runs, the way the player's
/// `boot_project` opens their outputs after the authored settings load.
pub(super) fn start_packages(app: &mut App, project_root: &Path, role: RuntimeRole) -> Result<(), PlayError> {
    let manifest = load_manifest(project_root, "play mode package starts")?;
    let packages = manifest.resolve_engine_packages().map_err(|err| {
        PlayError::backend(format!(
            "failed to resolve engine packages for play mode package starts: {err}"
        ))
    })?;
    for start in acacia_editor_protocol::editor_registry()
        .entries::<super::PlayStart>()
        .iter()
        .filter(|start| {
            packages.contains(start.package) && engine_package_runs_in_role(start.package, role.is_server())
        })
    {
        (start.start)(app, project_root);
    }
    Ok(())
}

/// Resolve the source project's declared native C-ABI plugins for editor play
/// of `role`, whose features select the scripts each one links.
///
/// Delegates to the same resolver `acacia build` uses
/// (`acacia_project::native_plugins`), so play mode agrees with the build on
/// both names a plugin crate carries: the Cargo `[package].name` we show the
/// user, and the `[lib].name` cargo actually names the compiled dylib after.
/// Entries come back sorted by manifest key for a deterministic load order
/// across play sessions.
///
/// Note the parity gap vs. `acacia build`: this loads whatever is already built
/// under `<crate>/target/debug` and never invokes cargo, so a plugin must be
/// built (or rebuilt) out-of-band before pressing Play. The native-play loader
/// turns a missing artifact into a fatal, actionable error.
pub(super) fn resolve_native_plugins(
    project_root: &Path,
    role: RuntimeRole,
) -> Result<Vec<ResolvedNativePlugin>, PlayError> {
    let manifest = load_manifest(project_root, "play mode native plugins")?;
    if manifest.native_plugins.is_empty() {
        return Ok(Vec::new());
    }
    resolve_native_plugins_for_target(project_root, &manifest, TARGET_TRIPLE, role, None, &|| false)
        .map_err(|err| PlayError::backend(format!("failed to resolve native plugins for play mode: {err}")))
}

/// The libraries the source project ships built for the target this process
/// runs on, each checked against it. They load where they are, so nothing is
/// built before Play; a map that leaves this target out is an error naming the
/// plugin.
pub(super) fn resolve_prebuilt_plugins(project_root: &Path) -> Result<Vec<PrebuiltNativePlugin>, PlayError> {
    let manifest = load_manifest(project_root, "play mode native plugins")?;
    prebuilt_native_plugins(project_root, &manifest, TARGET_TRIPLE, |_| true)
        .map_err(|err| PlayError::backend(format!("failed to resolve native plugins for play mode: {err}")))
}
