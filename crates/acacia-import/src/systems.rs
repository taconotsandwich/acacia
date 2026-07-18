use acacia_ecs::{Res, ResMut};
use acacia_loader::AssetServer;

use crate::pipeline::ImportPipeline;
use crate::watcher::{AssetWatcher, WatchEvent};

/// System that polls the `AssetWatcher` for filesystem events and triggers
/// reloads for any modified or created assets tracked by the `ImportPipeline`.
///
/// Register this system in your app's `EarlyUpdate` phase after inserting
/// `AssetWatcher` and `ImportPipeline` as resources.
pub fn poll_watcher_system(
    watcher: Res<AssetWatcher>,
    mut pipeline: ResMut<ImportPipeline>,
    server: Res<AssetServer>,
) {
    let events = watcher.drain();
    for event in events {
        match &event {
            WatchEvent::Modified(path) | WatchEvent::Created(path) => {
                // Re-import the changed source file through the import pipeline.
                // This updates the cached artifact with the new content.
                let asset_id = match pipeline.import_file(path) {
                    Ok(id) => id,
                    Err(_) => continue,
                };

                // Read the imported artifact from the cache directory.
                let cache_file = pipeline.cache_path(asset_id);
                let bytes = match std::fs::read(&cache_file) {
                    Ok(b) => b,
                    Err(_) => continue,
                };

                server.request_reload(asset_id, bytes);
            }
            WatchEvent::Removed(path) => {
                // Convert the absolute path to a relative path against the asset dir.
                let relative = path
                    .strip_prefix(pipeline.asset_dir())
                    .unwrap_or(path)
                    .to_string_lossy()
                    .replace('\\', "/");
                let registry_path = format!("assets/{relative}");

                let asset_id = match pipeline.registry().lookup_by_path(&registry_path) {
                    Some(entry) => entry.id,
                    None => continue,
                };

                server.mark_missing(asset_id);
            }
        }
    }
}
