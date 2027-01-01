use std::sync::{Arc, Mutex};
use std::time::Duration;

use acacia_app::App;
use acacia_core::{PersistenceError, SavePayload};
use acacia_storage::{PersistenceBackend, SaveSystem};

use crate::persistence::install_persistence_resources;

/// A slow disk: every write takes a while, then records its key. A write
/// to `saves/slot_1.bin` fails.
#[derive(Default)]
struct SlowBackend {
    written: Arc<Mutex<Vec<String>>>,
}

impl PersistenceBackend for SlowBackend {
    fn read(&self, _key: &str) -> Result<Option<Vec<u8>>, PersistenceError> {
        Ok(None)
    }

    fn write(&self, key: &str, _data: &[u8]) -> Result<(), PersistenceError> {
        std::thread::sleep(Duration::from_millis(100));
        if key == "saves/slot_1.bin" {
            return Err(PersistenceError::IO("the disk is full".to_owned()));
        }
        self.written.lock().unwrap().push(key.to_owned());
        Ok(())
    }

    fn delete(&self, _key: &str) -> Result<(), PersistenceError> {
        Ok(())
    }

    fn list_keys(&self, _prefix: &str) -> Result<Vec<String>, PersistenceError> {
        Ok(Vec::new())
    }
}

fn payload(data: Vec<u8>) -> SavePayload {
    SavePayload {
        data,
        ..SavePayload::default()
    }
}

#[test]
fn shutdown_waits_for_the_writes_scripts_started() {
    let backend = SlowBackend::default();
    let written = backend.written.clone();
    let save_system = SaveSystem::new(backend, 2);
    let mut app = App::new();
    install_persistence_resources(&mut app, save_system.clone());

    drop(save_system.write_raw_async("slot_0", payload(vec![1])).unwrap());
    app.shutdown().unwrap();

    assert_eq!(*written.lock().unwrap(), vec!["saves/slot_0.bin".to_owned()]);
}

#[test]
fn shutdown_waits_for_the_options_writes_scripts_started() {
    let backend = SlowBackend::default();
    let written = backend.written.clone();
    let save_system = SaveSystem::new(backend, 2);
    let mut app = App::new();
    install_persistence_resources(&mut app, save_system.clone());

    drop(save_system.options().save_raw(7, vec![1]).unwrap());
    app.shutdown().unwrap();

    assert_eq!(*written.lock().unwrap(), vec!["options.bin".to_owned()]);
}

#[test]
fn failed_writes_are_taken_from_the_store_each_frame_and_at_shutdown() {
    let save_system = SaveSystem::new(SlowBackend::default(), 2);
    let mut app = App::new();
    install_persistence_resources(&mut app, save_system.clone());

    drop(save_system.write_raw_async("slot_1", payload(vec![1])).unwrap());
    save_system.flush(Duration::from_secs(10)).unwrap();
    app.run_once();
    assert_eq!(save_system.take_failed_writes(), Vec::new());

    drop(save_system.write_raw_async("slot_1", payload(vec![2])).unwrap());
    app.shutdown().unwrap();
    assert_eq!(save_system.take_failed_writes(), Vec::new());
}

fn app_that_loses_focus(save_system: &SaveSystem) -> App {
    let mut app = App::new();
    install_persistence_resources(&mut app, save_system.clone());
    app.world.insert_resource(acacia_app::ApplicationFocus::default());
    app.world
        .resource_mut::<acacia_app::ApplicationFocus>()
        .set_focused(true);
    app.run_once();
    app.run_once();
    app.world
        .resource_mut::<acacia_app::ApplicationFocus>()
        .set_focused(false);
    app.run_once();
    app
}

#[test]
fn losing_focus_flushes_the_writes_still_queued() {
    let backend = SlowBackend::default();
    let written = backend.written.clone();
    let save_system = SaveSystem::new(backend, 2);
    let mut app = app_that_loses_focus(&save_system);

    drop(save_system.write_raw_async("slot_0", payload(vec![1])).unwrap());
    app.world
        .resource_mut::<acacia_app::ApplicationFocus>()
        .set_focused(true);
    app.run_once();
    app.world
        .resource_mut::<acacia_app::ApplicationFocus>()
        .set_focused(false);
    app.run_once();
    app.run_once();

    assert_eq!(*written.lock().unwrap(), vec!["saves/slot_0.bin".to_owned()]);
}

#[test]
fn losing_focus_with_nothing_queued_writes_nothing() {
    let backend = SlowBackend::default();
    let written = backend.written.clone();
    let save_system = SaveSystem::new(backend, 2);
    let mut app = app_that_loses_focus(&save_system);

    app.run_once();

    assert_eq!(save_system.flush(Duration::ZERO), Ok(()));
    assert!(written.lock().unwrap().is_empty());
}

#[test]
fn an_options_handler_runs_in_the_frame_after_the_save() {
    let save_system = SaveSystem::new(SlowBackend::default(), 2);
    let mut app = App::new();
    install_persistence_resources(&mut app, save_system.clone());
    let heard = Arc::new(Mutex::new(Vec::new()));
    let (hears, frames) = (heard.clone(), Arc::new(Mutex::new(0)));
    let now = frames.clone();
    save_system.options().on_changed_raw(
        7,
        Arc::new(move |bytes| hears.lock().unwrap().push((*now.lock().unwrap(), bytes.to_vec()))),
    );
    let options = save_system.options();
    let frame = frames.clone();
    app.add_system(acacia_ecs::Phase::Update, move || {
        if *frame.lock().unwrap() == 1 {
            drop(options.save_raw(7, vec![1]).unwrap());
        }
    });

    for number in 1..=3 {
        *frames.lock().unwrap() = number;
        app.update();
        assert_eq!(heard.lock().unwrap().len(), usize::from(number > 1));
    }

    assert_eq!(*heard.lock().unwrap(), vec![(2, vec![1])]);
}
