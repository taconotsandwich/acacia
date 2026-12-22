use std::collections::BTreeMap;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use acacia_core::{PersistenceError, SavePayload, SaveTask};

use super::{MAX_FAILED_WRITES, Runner, Worker};
use crate::{PersistenceBackend, SaveSystem};

/// How long a test waits for operations that touch only memory or a
/// temporary directory; it only stops one that never finishes.
pub(crate) const LONG: Duration = Duration::from_secs(10);

/// Every backend write waits here until the test opens it.
#[derive(Default)]
struct Gate {
    open: Mutex<bool>,
    opened: Condvar,
}

impl Gate {
    fn pass(&self) {
        let mut open = self.open.lock().unwrap();
        while !*open {
            open = self.opened.wait(open).unwrap();
        }
    }

    fn open(&self) {
        *self.open.lock().unwrap() = true;
        self.opened.notify_all();
    }
}

/// An in-memory backend whose writes wait at a gate.
struct GatedBackend {
    gate: Arc<Gate>,
    data: Mutex<BTreeMap<String, Vec<u8>>>,
}

impl PersistenceBackend for GatedBackend {
    fn read(&self, key: &str) -> Result<Option<Vec<u8>>, PersistenceError> {
        Ok(self.data.lock().unwrap().get(key).cloned())
    }

    fn write(&self, key: &str, data: &[u8]) -> Result<(), PersistenceError> {
        self.gate.pass();
        self.data.lock().unwrap().insert(key.to_owned(), data.to_vec());
        Ok(())
    }

    fn delete(&self, key: &str) -> Result<(), PersistenceError> {
        self.data.lock().unwrap().remove(key);
        Ok(())
    }

    fn list_keys(&self, prefix: &str) -> Result<Vec<String>, PersistenceError> {
        Ok(self
            .data
            .lock()
            .unwrap()
            .keys()
            .filter(|key| key.starts_with(prefix))
            .cloned()
            .collect())
    }
}

/// A backend that panics on every write, delete and slot read, each with a
/// different kind of payload. It holds no options document and lists no
/// keys, so the store builds and a write reaches it.
struct PanickingBackend;

impl PersistenceBackend for PanickingBackend {
    fn read(&self, key: &str) -> Result<Option<Vec<u8>>, PersistenceError> {
        if key.starts_with("saves/") {
            std::panic::panic_any(7_u32);
        }
        Ok(None)
    }

    fn write(&self, _key: &str, _data: &[u8]) -> Result<(), PersistenceError> {
        panic!("the disk is on fire");
    }

    fn delete(&self, key: &str) -> Result<(), PersistenceError> {
        panic!("cannot delete {key}");
    }

    fn list_keys(&self, _prefix: &str) -> Result<Vec<String>, PersistenceError> {
        Ok(Vec::new())
    }
}

fn gated_store() -> (SaveSystem, Arc<Gate>) {
    let gate = Arc::new(Gate::default());
    let backend = GatedBackend {
        gate: gate.clone(),
        data: Mutex::default(),
    };
    (SaveSystem::new(backend, 4), gate)
}

/// A version-0 payload of `data` with no metadata or thumbnail.
fn bytes(data: Vec<u8>) -> SavePayload {
    SavePayload {
        data,
        ..SavePayload::default()
    }
}

/// The result of a task whose operation a flush has waited for.
pub(crate) fn finished<T: Send + 'static>(task: SaveTask<T>) -> Result<T, PersistenceError> {
    assert!(task.is_done(), "the operation has not finished");
    match task.try_take() {
        Ok(result) => result,
        Err(_) => panic!("a finished operation has no result"),
    }
}

#[test]
fn slot_operations_run_one_at_a_time_in_the_order_they_started() {
    let (store, gate) = gated_store();
    let first_write = store.write_raw_async("slot_0", bytes(vec![1])).unwrap();
    let first_read = store.read_raw_async("slot_0").unwrap();
    let second_write = store.write_raw_async("slot_0", bytes(vec![2])).unwrap();
    let second_read = store.read_raw_async("slot_0").unwrap();

    gate.open();
    store.flush(LONG).unwrap();

    finished(first_write).unwrap();
    assert_eq!(finished(first_read).unwrap().expect("the first write").data, vec![1]);
    finished(second_write).unwrap();
    assert_eq!(finished(second_read).unwrap().expect("the second write").data, vec![2]);
}

#[test]
fn flush_names_the_operations_left_when_its_time_runs_out() {
    let (store, gate) = gated_store();
    let first = store.write_raw_async("slot_0", bytes(vec![1])).unwrap();
    let second = store.write_raw_async("slot_1", bytes(vec![2])).unwrap();

    assert_eq!(
        store.flush(Duration::ZERO),
        Err(PersistenceError::FlushTimedOut { pending: 2 })
    );
    assert_eq!(
        store.flush(Duration::from_millis(20)),
        Err(PersistenceError::FlushTimedOut { pending: 2 })
    );

    gate.open();
    store.flush(LONG).unwrap();
    finished(first).unwrap();
    finished(second).unwrap();
}

#[test]
fn flush_returns_at_once_when_no_operation_is_pending() {
    let (store, _closed) = gated_store();
    assert_eq!(store.flush(Duration::ZERO), Ok(()));

    let exists = store.exists_async("slot_0").unwrap();
    store.flush(LONG).unwrap();
    assert_eq!(finished(exists), Ok(false));
    assert_eq!(store.flush(Duration::ZERO), Ok(()));
}

#[test]
fn each_store_runs_its_operations_apart_from_other_stores() {
    let (blocked, gate) = gated_store();
    let stuck = blocked.write_raw_async("slot_0", bytes(vec![1])).unwrap();

    let (other, other_gate) = gated_store();
    other_gate.open();
    let write = other.write_raw_async("slot_0", bytes(vec![2])).unwrap();
    other.flush(LONG).unwrap();
    finished(write).unwrap();

    gate.open();
    blocked.flush(LONG).unwrap();
    finished(stuck).unwrap();
}

#[test]
fn a_dropped_task_still_runs_its_operation() {
    let (store, gate) = gated_store();
    drop(store.write_raw_async("slot_0", bytes(vec![1])).unwrap());

    gate.open();
    store.flush(LONG).unwrap();
    assert!(store.exists("slot_0").unwrap());
}

#[test]
fn an_operation_that_panics_fails_its_task_and_the_worker_goes_on() {
    let store = SaveSystem::new(PanickingBackend, 4);
    let write = store.write_raw_async("slot_0", bytes(vec![1])).unwrap();
    let delete = store.delete_slot_async("slot_1").unwrap();
    let read = store.read_raw_async("slot_0").unwrap();
    let list = store.list_slots_async().unwrap();
    store.flush(LONG).unwrap();

    assert_eq!(
        finished(write),
        Err(PersistenceError::WorkerPanicked("the disk is on fire".to_owned()))
    );
    assert_eq!(
        finished(delete),
        Err(PersistenceError::WorkerPanicked(
            "cannot delete saves/slot_1.bin".to_owned()
        ))
    );
    assert_eq!(
        finished(read),
        Err(PersistenceError::WorkerPanicked(
            "a panic with a non-string payload".to_owned()
        ))
    );
    assert_eq!(finished(list), Ok(Vec::new()));
}

/// A backend whose reads, writes and deletes all fail, naming the key, and
/// that lists no keys, so a write reaches it.
struct FailingBackend;

impl PersistenceBackend for FailingBackend {
    fn read(&self, key: &str) -> Result<Option<Vec<u8>>, PersistenceError> {
        Err(PersistenceError::IO(format!("cannot read {key}")))
    }

    fn write(&self, key: &str, _data: &[u8]) -> Result<(), PersistenceError> {
        Err(PersistenceError::IO(format!("cannot write {key}")))
    }

    fn delete(&self, key: &str) -> Result<(), PersistenceError> {
        Err(PersistenceError::IO(format!("cannot delete {key}")))
    }

    fn list_keys(&self, _prefix: &str) -> Result<Vec<String>, PersistenceError> {
        Ok(Vec::new())
    }
}

#[test]
fn the_store_keeps_its_failed_writes_until_they_are_taken() {
    let store = SaveSystem::new(FailingBackend, 4);
    let write = store.write_raw_async("slot_0", bytes(vec![1])).unwrap();
    drop(store.read_raw_async("slot_0").unwrap());
    drop(store.exists_async("slot_0").unwrap());
    drop(store.list_slots_async().unwrap());
    drop(store.delete_slot_async("slot_1").unwrap());
    store.flush(LONG).unwrap();

    assert_eq!(
        finished(write),
        Err(PersistenceError::IO("cannot write saves/slot_0.bin".to_owned()))
    );
    assert_eq!(
        store.take_failed_writes(),
        vec![
            PersistenceError::IO("cannot write saves/slot_0.bin".to_owned()),
            PersistenceError::IO("cannot delete saves/slot_1.bin".to_owned()),
        ]
    );
    assert_eq!(store.take_failed_writes(), Vec::new());
}

#[test]
fn a_write_that_panics_is_a_failed_write() {
    let store = SaveSystem::new(PanickingBackend, 4);
    drop(store.write_raw_async("slot_0", bytes(vec![1])).unwrap());
    store.flush(LONG).unwrap();
    assert_eq!(
        store.take_failed_writes(),
        vec![PersistenceError::WorkerPanicked("the disk is on fire".to_owned())]
    );
}

#[test]
fn the_store_keeps_only_its_latest_failed_writes() {
    let slots = u32::try_from(MAX_FAILED_WRITES).unwrap() + 2;
    let store = SaveSystem::new(FailingBackend, slots);
    for slot in 0..slots {
        drop(store.write_raw_async(&format!("slot_{slot}"), bytes(vec![1])).unwrap());
    }
    store.flush(LONG).unwrap();

    let failed = store.take_failed_writes();
    assert_eq!(failed.len(), MAX_FAILED_WRITES);
    assert_eq!(
        failed[0],
        PersistenceError::IO("cannot write saves/slot_2.bin".to_owned())
    );
    assert_eq!(
        failed[MAX_FAILED_WRITES - 1],
        PersistenceError::IO(format!("cannot write saves/slot_{}.bin", slots - 1))
    );
}

#[test]
fn a_task_is_not_done_until_its_operation_has_finished() {
    let (store, gate) = gated_store();
    let write = store.write_raw_async("slot_0", bytes(vec![1])).unwrap();
    assert!(!write.is_done());

    gate.open();
    store.flush(LONG).unwrap();
    assert!(write.is_done());
}

#[test]
fn flush_counts_only_the_operations_still_unfinished() {
    let (store, gate) = gated_store();
    let exists = store.exists_async("slot_0").unwrap();
    store.flush(LONG).unwrap();
    finished(exists).unwrap();

    let first = store.write_raw_async("slot_0", bytes(vec![1])).unwrap();
    let second = store.write_raw_async("slot_1", bytes(vec![2])).unwrap();
    assert_eq!(
        store.flush(Duration::ZERO),
        Err(PersistenceError::FlushTimedOut { pending: 2 })
    );

    gate.open();
    store.flush(LONG).unwrap();
    finished(first).unwrap();
    finished(second).unwrap();
}

struct SignalOnThreadExit(std::sync::mpsc::Sender<()>);

impl Drop for SignalOnThreadExit {
    fn drop(&mut self) {
        let _ = self.0.send(());
    }
}

thread_local! {
    static EXIT_SIGNAL: std::cell::RefCell<Option<SignalOnThreadExit>> = const { std::cell::RefCell::new(None) };
}

#[test]
fn the_worker_thread_ends_once_its_worker_is_dropped() {
    let (sender, receiver) = std::sync::mpsc::channel();
    let worker = super::Worker::new(super::Runner::Idle);
    let task = worker.submit(super::Operation::Read, move || {
        EXIT_SIGNAL.with(|signal| *signal.borrow_mut() = Some(SignalOnThreadExit(sender)));
        Ok(())
    });
    worker.flush(LONG).unwrap();
    finished(task).unwrap();
    assert!(receiver.try_recv().is_err(), "the thread ended while its worker lived");

    drop(worker);
    receiver
        .recv_timeout(LONG)
        .expect("the worker thread outlived its worker");
}

#[test]
fn auto_save_starts_no_write_while_the_last_one_is_still_running() {
    let (store, gate) = gated_store();
    let produced = Arc::new(Mutex::new(0_u32));
    let counter = produced.clone();
    store
        .configure_auto_save_raw(Some(acacia_core::RawAutoSaveConfig {
            slot: "slot_0".to_owned(),
            interval_seconds: 1.0,
            payload_factory: Box::new(move || {
                *counter.lock().unwrap() += 1;
                Ok(bytes(vec![1]))
            }),
            on_started: None,
            on_completed: None,
            on_failed: None,
        }))
        .unwrap();

    assert!(store.tick_auto_save(1.0).unwrap());
    assert!(!store.tick_auto_save(1.0).unwrap());
    assert_eq!(*produced.lock().unwrap(), 1);

    gate.open();
    store.flush(LONG).unwrap();
    assert!(store.tick_auto_save(1.0).unwrap());
    store.flush(LONG).unwrap();
    assert_eq!(*produced.lock().unwrap(), 2);
}

type Log = Arc<Mutex<Vec<String>>>;

/// An auto-save of `slot_0` each second whose payload `payload` builds and
/// whose callbacks note in `log` what they heard, after `name`.
fn logged_auto_save(
    name: &'static str,
    log: &Log,
    payload: impl FnMut() -> Result<SavePayload, PersistenceError> + Send + Sync + 'static,
) -> acacia_core::RawAutoSaveConfig {
    let (started, completed, failed) = (log.clone(), log.clone(), log.clone());
    acacia_core::RawAutoSaveConfig {
        slot: "slot_0".to_owned(),
        interval_seconds: 1.0,
        payload_factory: Box::new(payload),
        on_started: Some(Box::new(move || {
            started.lock().unwrap().push(format!("{name} started"))
        })),
        on_completed: Some(Box::new(move || {
            completed.lock().unwrap().push(format!("{name} completed"))
        })),
        on_failed: Some(Box::new(move |error| {
            failed.lock().unwrap().push(format!("{name} failed: {error}"));
        })),
    }
}

fn entries(log: &Log) -> Vec<String> {
    log.lock().unwrap().clone()
}

#[test]
fn auto_save_reports_its_start_then_its_completion_on_the_next_tick() {
    let (store, gate) = gated_store();
    let log = Log::default();
    let built = log.clone();
    let config = logged_auto_save("auto", &log, move || {
        built.lock().unwrap().push("auto built".to_owned());
        Ok(bytes(vec![1]))
    });
    store.configure_auto_save_raw(Some(config)).unwrap();

    assert!(!store.tick_auto_save(0.5).unwrap());
    assert!(entries(&log).is_empty());
    assert!(store.tick_auto_save(0.5).unwrap());
    assert_eq!(entries(&log), ["auto started", "auto built"]);
    assert!(!store.tick_auto_save(5.0).unwrap());
    assert_eq!(entries(&log).len(), 2);

    gate.open();
    store.flush(LONG).unwrap();
    assert!(!store.tick_auto_save(0.5).unwrap());
    assert_eq!(entries(&log), ["auto started", "auto built", "auto completed"]);
    assert!(store.tick_auto_save(0.5).unwrap());
    store.flush(LONG).unwrap();
    assert!(!store.tick_auto_save(0.0).unwrap());
    assert_eq!(entries(&log)[3..], ["auto started", "auto built", "auto completed"]);
}

#[test]
fn auto_save_reports_a_payload_it_cannot_build_and_a_write_that_fails() {
    let log = Log::default();
    let store = SaveSystem::new(FailingBackend, 4);
    let config = logged_auto_save("auto", &log, || {
        Err(PersistenceError::InvalidArgument("no payload".to_owned()))
    });
    store.configure_auto_save_raw(Some(config)).unwrap();

    assert_eq!(
        store.tick_auto_save(1.0),
        Err(PersistenceError::InvalidArgument("no payload".to_owned()))
    );
    assert_eq!(entries(&log), ["auto started", "auto failed: no payload"]);

    let log = Log::default();
    let config = logged_auto_save("auto", &log, || Ok(bytes(vec![1])));
    store.configure_auto_save_raw(Some(config)).unwrap();
    assert!(store.tick_auto_save(1.0).unwrap());
    store.flush(LONG).unwrap();
    assert!(!store.tick_auto_save(0.0).unwrap());
    assert_eq!(
        entries(&log),
        ["auto started", "auto failed: I/O error: cannot write saves/slot_0.bin"]
    );

    let log = Log::default();
    let config = logged_auto_save("auto", &log, || Ok(bytes(vec![1])));
    store.configure_auto_save_raw(Some(config)).unwrap();
    store.configure_auto_save_raw(None).unwrap();
    let mut bad_slot = logged_auto_save("auto", &log, || Ok(bytes(vec![1])));
    bad_slot.slot = "Bad Slot".to_owned();
    assert!(store.configure_auto_save_raw(Some(bad_slot)).is_err());
    assert!(!store.tick_auto_save(1.0).unwrap());
    assert!(entries(&log).is_empty());
}

#[test]
fn a_new_auto_save_config_hears_nothing_of_the_write_the_last_one_started() {
    let (store, gate) = gated_store();
    let log = Log::default();
    let config = logged_auto_save("first", &log, || Ok(bytes(vec![1])));
    store.configure_auto_save_raw(Some(config)).unwrap();
    assert!(store.tick_auto_save(1.0).unwrap());

    let config = logged_auto_save("second", &log, || Ok(bytes(vec![2])));
    store.configure_auto_save_raw(Some(config)).unwrap();
    assert!(!store.tick_auto_save(1.0).unwrap());
    gate.open();
    store.flush(LONG).unwrap();
    assert!(store.tick_auto_save(1.0).unwrap());
    assert_eq!(entries(&log), ["first started", "second started"]);
    store.flush(LONG).unwrap();
    assert!(!store.tick_auto_save(0.0).unwrap());
    assert_eq!(entries(&log), ["first started", "second started", "second completed"]);
}

#[test]
fn a_callback_that_turns_auto_save_off_keeps_it_off() {
    let (store, gate) = gated_store();
    gate.open();
    let log = Log::default();
    let mut config = logged_auto_save("auto", &log, || Ok(bytes(vec![1])));
    let owner = store.clone();
    config.on_completed = Some(Box::new(move || owner.configure_auto_save_raw(None).unwrap()));
    store.configure_auto_save_raw(Some(config)).unwrap();

    assert!(store.tick_auto_save(1.0).unwrap());
    store.flush(LONG).unwrap();
    assert!(!store.tick_auto_save(1.0).unwrap());
    assert!(!store.tick_auto_save(1.0).unwrap());
    assert_eq!(entries(&log), ["auto started"]);
}

/// An in-memory backend that counts the writes it receives.
#[derive(Default)]
struct CountingBackend {
    writes: Arc<Mutex<Vec<String>>>,
}

impl PersistenceBackend for CountingBackend {
    fn read(&self, _key: &str) -> Result<Option<Vec<u8>>, PersistenceError> {
        Ok(None)
    }

    fn write(&self, key: &str, _data: &[u8]) -> Result<(), PersistenceError> {
        self.writes.lock().unwrap().push(key.to_owned());
        Ok(())
    }

    fn delete(&self, _key: &str) -> Result<(), PersistenceError> {
        Ok(())
    }

    fn list_keys(&self, _prefix: &str) -> Result<Vec<String>, PersistenceError> {
        Ok(Vec::new())
    }
}

fn deferred_store() -> (SaveSystem, Arc<Mutex<Vec<String>>>) {
    let backend = CountingBackend::default();
    let writes = backend.writes.clone();
    (
        SaveSystem::with_worker(backend, 4, Worker::new(Runner::Deferred)),
        writes,
    )
}

#[test]
fn deferred_operations_wait_for_a_flush_and_then_run_in_order() {
    let (store, writes) = deferred_store();
    let first = store.write_raw_async("slot_0", bytes(vec![1])).unwrap();
    let second = store.write_raw_async("slot_1", bytes(vec![2])).unwrap();

    assert!(writes.lock().unwrap().is_empty());
    assert!(!first.is_done());

    store.flush(LONG).unwrap();

    assert_eq!(
        *writes.lock().unwrap(),
        vec!["saves/slot_0.bin".to_owned(), "saves/slot_1.bin".to_owned()]
    );
    finished(first).unwrap();
    finished(second).unwrap();
}

#[test]
fn the_options_saved_in_one_deferred_frame_become_one_write() {
    let (store, writes) = deferred_store();
    let options = store.options();
    let first = options.save_raw(1, vec![1]).unwrap();
    let second = options.save_raw(2, vec![2]).unwrap();
    let third = options.save_raw(1, vec![3]).unwrap();

    store.flush(LONG).unwrap();

    assert_eq!(*writes.lock().unwrap(), vec!["options.bin".to_owned()]);
    finished(first).unwrap();
    finished(second).unwrap();
    finished(third).unwrap();
    assert_eq!(options.load_raw(1).unwrap(), Some(vec![3]));
}

#[test]
fn a_deferred_flush_that_is_out_of_time_leaves_the_rest_queued() {
    let (store, writes) = deferred_store();
    let write = store.write_raw_async("slot_0", bytes(vec![1])).unwrap();

    assert_eq!(
        store.flush(Duration::ZERO),
        Err(PersistenceError::FlushTimedOut { pending: 1 })
    );
    assert!(writes.lock().unwrap().is_empty());

    store.flush(LONG).unwrap();
    finished(write).unwrap();
    assert_eq!(store.flush(Duration::ZERO), Ok(()));
}
