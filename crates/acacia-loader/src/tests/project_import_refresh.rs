use super::*;
use crate::{AssetLoader, Handle, HandleState, LoadContext};
use core::time::Duration;
use std::time::Instant;

struct GameData(String);
impl acacia_core::Resource for GameData {}
impl acacia_core::Asset for GameData {
    const TYPE_NAME: &'static str = "GameData";
}

struct GameLoader;
impl AssetLoader for GameLoader {
    type Asset = GameData;
    fn load(&self, bytes: &[u8], _: &mut LoadContext) -> Result<GameData, AssetError> {
        Ok(GameData(String::from_utf8(bytes.to_vec()).unwrap()))
    }
    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}

fn mount(server: &mut AssetServer, project: &Path) {
    mount_project_imports(
        server,
        Arc::new(ProjectImportStore::open(project).unwrap()),
        ImportTarget::editor(),
    )
    .unwrap();
}

fn settle(server: &AssetServer, handle: &Handle<GameData>, expected: &str) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        server.process_dependencies();
        if !server.has_pending_import_refreshes()
            && handle.get().is_some_and(|data| data.0 == expected)
        {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "state={:?} error={:?}",
            handle.state(),
            handle.error()
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn remove_output(project: &Path) {
    let mut write = ProjectImportStore::begin_write(project).unwrap();
    write.remove_source_records(&AssetKey::project("assets/game.acaciadata").unwrap());
    write.commit().unwrap();
}

#[test]
fn replacing_imports_updates_shared_handles_and_retires_deleted_catalog_entries() {
    let project = tempfile::tempdir().unwrap();
    let target = ImportTarget::editor();
    let (id, _) = publish(project.path(), &target, b"first");
    let mut server = AssetServer::new();
    server.register_loader(GameLoader);
    mount(&mut server, project.path());
    let handle = server.load::<GameData>(id);
    settle(&server, &handle, "first");

    for value in ["second", "third"] {
        publish(project.path(), &target, value.as_bytes());
        mount(&mut server, project.path());
        settle(&server, &handle, value);
    }
    assert!(server.drain_events().iter().any(
        |event| matches!(event, crate::AssetEvent::Reloaded { id: reloaded } if *reloaded == id)
    ));

    remove_output(project.path());
    mount(&mut server, project.path());
    assert!(!server.has_catalog_entry(id));
    assert!(
        server
            .key_to_id("project://assets/game.acaciadata")
            .is_none()
    );
    assert!(server.fetch_raw_bytes(id).is_err());
    assert_eq!(handle.state(), HandleState::Missing);
    assert!(handle.get().is_none());

    publish(project.path(), &target, b"restored");
    mount(&mut server, project.path());
    settle(&server, &handle, "restored");
}

#[test]
fn mounting_imports_recovers_a_handle_that_previously_had_no_catalog() {
    let project = tempfile::tempdir().unwrap();
    let (id, _) = publish(project.path(), &ImportTarget::editor(), b"available");
    let mut server = AssetServer::new();
    server.register_loader(GameLoader);
    let handle = server.load::<GameData>(id);
    assert_eq!(handle.state(), HandleState::Failed);
    mount(&mut server, project.path());
    settle(&server, &handle, "available");
    assert!(handle.error().is_none());
}

#[cfg(feature = "async-loading")]
#[test]
fn replacing_imports_during_a_load_cannot_restore_the_old_generation() {
    use core::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Mutex, mpsc};
    struct BlockOnce {
        first: AtomicBool,
        started: mpsc::Sender<()>,
        resume: Mutex<mpsc::Receiver<()>>,
    }
    impl AssetLoader for BlockOnce {
        type Asset = GameData;
        fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<GameData, AssetError> {
            if self.first.swap(false, Ordering::SeqCst) {
                self.started.send(()).unwrap();
                self.resume
                    .lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(5))
                    .unwrap();
            }
            GameLoader.load(bytes, ctx)
        }
        fn extensions(&self) -> &[&str] {
            &["acaciadata"]
        }
    }
    let project = tempfile::tempdir().unwrap();
    let target = ImportTarget::editor();
    let (id, _) = publish(project.path(), &target, b"old");
    let (started_tx, started_rx) = mpsc::channel();
    let (resume_tx, resume_rx) = mpsc::channel();
    let mut server = AssetServer::new();
    server.register_loader(BlockOnce {
        first: AtomicBool::new(true),
        started: started_tx,
        resume: Mutex::new(resume_rx),
    });
    mount(&mut server, project.path());
    let handle = server.load::<GameData>(id);
    started_rx.recv_timeout(Duration::from_secs(5)).unwrap();
    remove_output(project.path());
    mount(&mut server, project.path());
    publish(project.path(), &target, b"new");
    mount(&mut server, project.path());
    server.process_dependencies();
    assert!(handle.get().is_none());
    resume_tx.send(()).unwrap();
    settle(&server, &handle, "new");
}
