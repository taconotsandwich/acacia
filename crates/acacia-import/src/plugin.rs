use acacia_app::{App, Plugin};
use acacia_ecs::Phase;
use acacia_loader::{AssetServer, hot_reload_system};

use crate::ProjectImportService;
use crate::systems::poll_watcher_system;
use crate::watcher::AssetWatcher;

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
#[path = "tests/plugin/mod.rs"]
mod tests;
