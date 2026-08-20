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
use acacia_loader::{AssetEvent, AssetServer, Text};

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
    let executable = crate::test_support::fixture_worker_path();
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
    // typed `Text`, which `AssetLoaderPlugin` already knows how to load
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
        .load_from_bytes::<Text>(id, &initial_bytes);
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
