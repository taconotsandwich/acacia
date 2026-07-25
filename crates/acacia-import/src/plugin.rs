use acacia_app::{App, Plugin};
use acacia_ecs::Phase;
use acacia_loader::{hot_reload_system, AssetServer};

use crate::systems::poll_watcher_system;
use crate::watcher::AssetWatcher;
use crate::ProjectImportService;

/// Schedules filesystem-driven asset hot reload.
///
/// This plugin wires the otherwise-dormant [`AssetWatcher`] +
/// [`poll_watcher_system`] machinery into a running app. On `build` it starts a
/// recursive filesystem watcher over the [`ProjectImportService`]'s asset directory
/// and schedules the poll + hot-reload systems in [`Phase::EarlyUpdate`]. When a
/// watched source file changes, `poll_watcher_system` re-imports it through the
/// same service and queues a reload; [`hot_reload_system`] applies it, which
/// makes the [`AssetServer`] emit `AssetEvent::Reloaded`. Downstream consumers
/// (e.g. the UI `ui_canvas_sync_system`) rebuild their state from the reloaded
/// content, so a running world picks up on-disk edits.
///
/// # Gating
///
/// The plugin is a no-op unless BOTH a [`ProjectImportService`] and an
/// [`AssetServer`] resource are already present (insert the service and add
/// `AssetLoaderPlugin` before this plugin). This scopes hot reload to
/// editor/dev contexts that run an import service over on-disk source assets: a
/// shipped game loads pre-baked packed assets and inserts no `ProjectImportService`,
/// so the watcher never starts. If the watcher itself cannot be created (e.g.
/// the directory does not exist), the plugin logs a warning and skips
/// scheduling rather than panicking at tick time on a missing resource.
///
/// The service is treated as the single source of truth for the watched
/// directory: `poll_watcher_system` re-imports through this same service, so
/// the asset ids it produces match the assets the `AssetServer` already loaded.
#[derive(Debug, Default, Clone, Copy)]
pub struct AssetWatcherPlugin;

impl Plugin for AssetWatcherPlugin {
    fn build(&self, app: &mut App) {
        let Some(watch_dir) = app
            .world
            .get_resource::<ProjectImportService>()
            .map(|service| service.asset_dir().to_path_buf())
        else {
            tracing::warn!(
                "AssetWatcherPlugin: no ProjectImportService resource present; asset hot reload disabled"
            );
            return;
        };

        if app.world.get_resource::<AssetServer>().is_none() {
            tracing::warn!(
                "AssetWatcherPlugin: no AssetServer resource present (add AssetLoaderPlugin \
                 first); asset hot reload disabled"
            );
            return;
        }

        let watcher = match AssetWatcher::new(&watch_dir) {
            Ok(watcher) => watcher,
            Err(error) => {
                tracing::warn!(
                    watch_dir = %watch_dir.display(),
                    %error,
                    "AssetWatcherPlugin: failed to start filesystem watcher; asset hot reload \
                     disabled"
                );
                return;
            }
        };

        app.add_resource(watcher);
        // `poll_watcher_system` drains the watcher and queues reloads via
        // `AssetServer::request_reload`; `hot_reload_system` applies those
        // queued reloads (its only production producer is the poll system), so
        // both belong together in the same phase as `asset_tick_system`, which
        // pumps the resulting `AssetEvent::Reloaded` into the ECS event queue.
        app.add_system(Phase::EarlyUpdate, poll_watcher_system);
        app.add_system(Phase::EarlyUpdate, hot_reload_system);
    }
}

#[cfg(test)]
mod tests {
    use super::AssetWatcherPlugin;

    use crate::watcher::AssetWatcher;
    use acacia_app::App;
    use acacia_loader::AssetLoaderPlugin;

    #[cfg(feature = "import-worker-fixtures")]
    use std::time::Duration;

    #[cfg(feature = "import-worker-fixtures")]
    use acacia_core::AssetId;
    #[cfg(feature = "import-worker-fixtures")]
    use acacia_ecs::{Phase, Resource, World};
    #[cfg(feature = "import-worker-fixtures")]
    use acacia_loader::{AssetEvent, AssetServer, TextAsset};

    #[cfg(feature = "import-worker-fixtures")]
    use crate::{HostPluginRole, ProjectImportService};

    #[cfg(feature = "import-worker-fixtures")]
    fn copy_service(asset_dir: impl Into<std::path::PathBuf>) -> ProjectImportService {
        let asset_dir = asset_dir.into();
        let project_root = asset_dir
            .parent()
            .expect("asset directory has project root");
        std::fs::write(
            project_root.join("acacia.toml"),
            "[project]\nname = \"watcher-test\"\n\n[engine]\nversion = \"acacia-test-engine\"\n\n[engine.packages]\nenabled = []\n",
        )
        .expect("write project manifest");
        let executable = std::path::PathBuf::from(
            std::env::var_os("ACACIA_IMPORT_FIXTURE_WORKER_PATH")
                .expect("ACACIA_IMPORT_FIXTURE_WORKER_PATH must name the prebuilt fixture worker"),
        );
        assert!(
            executable.is_absolute(),
            "ACACIA_IMPORT_FIXTURE_WORKER_PATH must be absolute"
        );
        let executable = executable
            .canonicalize()
            .expect("fixture worker path must exist");
        assert!(executable.is_file(), "fixture worker path must name a file");
        ProjectImportService::open_with_worker(
            project_root,
            HostPluginRole::Client,
            &acacia_asset::ImportTarget::default(),
            &executable,
        )
        .expect("fixture import service must start")
    }

    /// Create a canonicalized temp directory. Canonicalizing resolves macOS
    /// symlinks (e.g. `/var` -> `/private/var`) so the paths the OS watcher
    /// reports strip cleanly against the service's `asset_dir`, keeping the
    /// re-imported asset id equal to the one loaded up front.
    #[cfg(feature = "import-worker-fixtures")]
    fn canonical_temp_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir()
            .join(format!("acacia-watcher-plugin-{tag}-{}", AssetId::new()))
            .join("assets");
        std::fs::create_dir_all(&dir).expect("create temp dir");
        std::fs::canonicalize(&dir).unwrap_or(dir)
    }

    #[cfg(feature = "import-worker-fixtures")]
    #[derive(Default)]
    struct ReloadLog(Vec<AssetId>);
    #[cfg(feature = "import-worker-fixtures")]
    impl Resource for ReloadLog {}

    /// Records the `AssetEvent::Reloaded` ids delivered to the ECS event queue
    /// each frame. This is the exact seam `ui_canvas_sync_system` reads, so it
    /// proves the reload reaches the ECS, not just the asset store.
    #[cfg(feature = "import-worker-fixtures")]
    fn record_reloaded(world: &mut World) {
        let ids: Vec<AssetId> = world
            .read_events::<AssetEvent>()
            .map(|events| {
                events
                    .iter()
                    .filter_map(|event| match event {
                        AssetEvent::Reloaded { id } => Some(*id),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        if !ids.is_empty() {
            world.resource_mut::<ReloadLog>().0.extend(ids);
        }
    }

    #[test]
    fn no_op_without_import_service() {
        let mut app = App::new();
        app.add_plugin(AssetLoaderPlugin);
        app.add_plugin(AssetWatcherPlugin);
        assert!(
            app.world.get_resource::<AssetWatcher>().is_none(),
            "watcher must not start without a ProjectImportService"
        );
    }

    #[test]
    #[cfg(feature = "import-worker-fixtures")]
    fn no_op_without_asset_server() {
        let asset_dir = canonical_temp_dir("no-server");

        let mut app = App::new();
        let service = copy_service(&asset_dir);
        app.add_resource(service);
        // No AssetLoaderPlugin -> no AssetServer.
        app.add_plugin(AssetWatcherPlugin);

        assert!(
            app.world.get_resource::<AssetWatcher>().is_none(),
            "watcher must not start without an AssetServer"
        );

        std::fs::remove_dir_all(&asset_dir).ok();
    }

    #[test]
    #[cfg(feature = "import-worker-fixtures")]
    fn starts_watcher_and_ticks_when_prerequisites_present() {
        let asset_dir = canonical_temp_dir("ready");

        let mut app = App::new();
        app.add_plugin(AssetLoaderPlugin);
        let service = copy_service(&asset_dir);
        app.add_resource(service);
        app.add_plugin(AssetWatcherPlugin);

        assert!(
            app.world.get_resource::<AssetWatcher>().is_some(),
            "watcher should start when ProjectImportService + AssetServer are present"
        );

        // A tick must run poll_watcher_system + hot_reload_system without
        // panicking (all required resources are present).
        app.update();

        std::fs::remove_dir_all(&asset_dir).ok();
    }

    #[test]
    #[cfg(feature = "import-worker-fixtures")]
    fn on_disk_change_reloads_asset_and_emits_reloaded_event() {
        let asset_dir = canonical_temp_dir("e2e");

        // A `.txt` source is copied verbatim by `CopyImporter` and
        // typed `TextAsset`, which `AssetLoaderPlugin` already knows how to load
        // and reload. This exercises the real import -> store -> load -> reload
        // path with no bespoke test importer or loader.
        let source = asset_dir.join("doc.txt");
        std::fs::write(&source, b"one").expect("write source");

        let service = copy_service(&asset_dir);
        let outcome = service.import_file(&source).expect("import doc.txt");
        let id = outcome.asset_id;
        let output_path = outcome
            .artifacts
            .iter()
            .find(|artifact| artifact.asset_id == id)
            .map(|artifact| artifact.output_path.as_path())
            .expect("primary import artifact");
        let initial_bytes = std::fs::read(output_path).expect("read import artifact");

        let mut app = App::new();
        app.add_plugin(AssetLoaderPlugin);
        // Load the asset via the AssetServer under the service's id so the
        // reload (which looks the handle up by id) finds it.
        let handle = app
            .world
            .get_resource::<AssetServer>()
            .expect("asset server")
            .load_from_bytes::<TextAsset>(id, &initial_bytes);
        assert_eq!(handle.get().unwrap().text, "one");

        app.add_resource(service);
        app.add_resource(ReloadLog::default());
        app.add_plugin(AssetWatcherPlugin);
        app.add_exclusive_system(Phase::LateUpdate, record_reloaded);

        assert!(
            app.world.get_resource::<AssetWatcher>().is_some(),
            "watcher should be scheduled"
        );

        // Establish a baseline frame with the watcher live, then edit on disk.
        app.update();
        std::fs::write(&source, b"two").expect("modify source");

        // Pump frames until the change propagates. Filesystem notification has
        // OS-dependent latency, so poll several times with short sleeps. Once the
        // asset data has swapped we stop sleeping and spin a few more frames to
        // let the resulting event drain into the double-buffered ECS queue.
        let mut content_ok = false;
        let mut event_ok = false;
        for _ in 0..40 {
            if !content_ok {
                std::thread::sleep(Duration::from_millis(100));
            }
            app.update();
            content_ok = content_ok || handle.get().map(|doc| doc.text == "two").unwrap_or(false);
            event_ok = event_ok || app.world.resource::<ReloadLog>().0.contains(&id);
            if content_ok && event_ok {
                break;
            }
        }

        assert!(content_ok, "asset content did not hot-reload to 'two'");
        assert_eq!(handle.get().unwrap().text, "two");
        assert!(
            event_ok,
            "expected an AssetEvent::Reloaded for the changed asset to reach the ECS event queue"
        );

        std::fs::remove_dir_all(&asset_dir).ok();
    }
}
