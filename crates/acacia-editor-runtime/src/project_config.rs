use std::path::Path;

use acacia_app::App;
use acacia_editor_play::PlayError;
use acacia_paths::AcaciaPaths;
use acacia_project::bundle_staging::{host_platform_token, stage_editor_play_native_payload};
use acacia_project::manifest::{ManifestError, ProjectManifest};
use acacia_project::native_plugins::{
    PrebuiltNativePlugin, ResolvedNativePlugin, TARGET_TRIPLE, prebuilt_native_plugins,
};
use acacia_runtime::{OffscreenScreen, PlayerComposition, PlayerGraphics, PlayerOutput};

use super::failed_loads::ServedImports;
use super::presenter::{self, PlayAdapter};
use acacia_scripting_ffi::ffi::application::editor_play_native_payload_dir;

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

/// The engine packages the project enables, with every package they require.
pub(super) fn engine_packages(project_root: &Path) -> Result<Vec<String>, PlayError> {
    let manifest = load_manifest(project_root, "the player's packages")?;
    let packages = manifest
        .resolve_engine_packages()
        .map_err(|error| PlayError::backend(format!("failed to resolve the player's packages: {error}")))?;
    Ok(packages.enabled().to_vec())
}

pub(super) fn configure_fixed_timestep(app: &mut App, project_root: &Path) -> Result<(), PlayError> {
    let manifest = load_manifest(project_root, "the play-mode clock")?;
    let packages = manifest
        .resolve_engine_packages()
        .map_err(|error| PlayError::backend(format!("failed to resolve play-mode clock packages: {error}")))?;
    acacia_runtime::configure_fixed_timestep(app, packages.enabled())
        .map_err(|error| PlayError::backend(error.to_string()))
}

/// Serve the project's imported assets to `app`, which already carries an
/// asset server, from the import store the editor writes, and keep the
/// generation served as the world's [`ServedImports`].
pub(super) fn mount_project_imports(app: &mut App, project_root: &Path) -> Result<(), PlayError> {
    let store = std::sync::Arc::new(
        acacia_asset::ProjectImportStore::open(project_root)
            .map_err(|error| PlayError::backend(format!("failed to open Play imports: {error}")))?,
    );
    let target = acacia_asset::ImportTarget::editor();
    acacia_loader::development::mount_project_imports(
        app.world.resource_mut::<acacia_loader::AssetServer>(),
        store.clone(),
        target.clone(),
    )
    .map_err(|error| PlayError::backend(format!("failed to mount imported Play assets: {error}")))?;
    if let Some(presenter) = presenter::linked() {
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

/// Apply runtime packages declared by the source project manifest before
/// loading the authored world. This mirrors `acacia build`'s explicit
/// `[engine.packages]` model for editor play.
pub(super) fn apply_engine_packages(
    app: &mut App,
    project_root: &Path,
    screen: OffscreenScreen,
    adapter: PlayAdapter,
    linked_packages: &[&str],
) -> Result<(), PlayError> {
    let manifest = load_manifest(project_root, "play mode")?;
    let packages = manifest
        .resolve_engine_packages()
        .map_err(|err| PlayError::backend(format!("failed to resolve engine packages for play mode: {err}")))?;
    // The packages the project names are the ones a host links by feature; a
    // package they require is linked whenever they are, so only the roots are
    // checked against what the host reports.
    if let Some(package) = first_unlinked_package(linked_packages, packages.requested().iter().map(String::as_str)) {
        return Err(PlayError::backend(format!(
            "engine package `{package}` is not linked into this Play host"
        )));
    }
    let graphics = if packages.contains("acacia-rendering") {
        presenter::install_device(app, project_root, adapter)?
    } else {
        PlayerGraphics::Open
    };
    PlayerComposition::new(
        packages.enabled().to_vec(),
        Default::default(),
        PlayerOutput::Offscreen(screen),
    )
    .add_plugins(app, graphics)
    .map_err(|error| PlayError::backend(error.to_string()))
}

/// The packages this crate links into every Play host through the runtime's
/// features.
const RUNTIME_PACKAGES: &[&str] = &["acacia-input", "acacia-rendering", "acacia-ui", "acacia-window"];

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

/// Start the packages the project enables, the way the player's
/// `boot_project` opens their outputs after the authored settings load.
pub(super) fn start_packages(app: &mut App, project_root: &Path) -> Result<(), PlayError> {
    let manifest = load_manifest(project_root, "play mode package starts")?;
    let packages = manifest.resolve_engine_packages().map_err(|err| {
        PlayError::backend(format!(
            "failed to resolve engine packages for play mode package starts: {err}"
        ))
    })?;
    for start in acacia_editor_protocol::editor_registry()
        .entries::<super::PlayStart>()
        .iter()
        .filter(|start| packages.contains(start.package))
    {
        (start.start)(app, project_root);
    }
    Ok(())
}

/// Resolve the source project's declared native C-ABI plugins for editor play.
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
pub(super) fn resolve_native_plugins(project_root: &Path) -> Result<Vec<ResolvedNativePlugin>, PlayError> {
    let manifest = load_manifest(project_root, "play mode native plugins")?;
    if manifest.native_plugins.is_empty() {
        return Ok(Vec::new());
    }
    acacia_project::native_plugins::resolve_native_plugins(project_root, &manifest, None, &|| false)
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
