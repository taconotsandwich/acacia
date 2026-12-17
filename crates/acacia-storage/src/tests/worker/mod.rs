use std::collections::BTreeMap;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use acacia_core::{PersistenceError, SaveTask};

use super::MAX_FAILED_WRITES;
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

/// A backend that panics on every write, delete and listing, each with a
/// different kind of payload.
struct PanickingBackend;

impl PersistenceBackend for PanickingBackend {
    fn read(&self, _key: &str) -> Result<Option<Vec<u8>>, PersistenceError> {
        Ok(None)
    }

    fn write(&self, _key: &str, _data: &[u8]) -> Result<(), PersistenceError> {
        panic!("the disk is on fire");
    }

    fn delete(&self, key: &str) -> Result<(), PersistenceError> {
        panic!("cannot delete {key}");
    }

    fn list_keys(&self, _prefix: &str) -> Result<Vec<String>, PersistenceError> {
        std::panic::panic_any(7_u32);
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
    let first_write = store.write_raw_async(0, vec![1], BTreeMap::new()).unwrap();
    let first_read = store.read_raw_async(0).unwrap();
    let second_write = store.write_raw_async(0, vec![2], BTreeMap::new()).unwrap();
    let second_read = store.read_raw_async(0).unwrap();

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
    let first = store.write_raw_async(0, vec![1], BTreeMap::new()).unwrap();
    let second = store.write_raw_async(1, vec![2], BTreeMap::new()).unwrap();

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

    let exists = store.exists_async(0).unwrap();
    store.flush(LONG).unwrap();
    assert_eq!(finished(exists), Ok(false));
    assert_eq!(store.flush(Duration::ZERO), Ok(()));
}

#[test]
fn each_store_runs_its_operations_apart_from_other_stores() {
    let (blocked, gate) = gated_store();
    let stuck = blocked.write_raw_async(0, vec![1], BTreeMap::new()).unwrap();

    let (other, other_gate) = gated_store();
    other_gate.open();
    let write = other.write_raw_async(0, vec![2], BTreeMap::new()).unwrap();
    other.flush(LONG).unwrap();
    finished(write).unwrap();

    gate.open();
    blocked.flush(LONG).unwrap();
    finished(stuck).unwrap();
}

#[test]
fn a_dropped_task_still_runs_its_operation() {
    let (store, gate) = gated_store();
    drop(store.write_raw_async(0, vec![1], BTreeMap::new()).unwrap());

    gate.open();
    store.flush(LONG).unwrap();
    assert!(store.exists(0).unwrap());
}

#[test]
fn an_operation_that_panics_fails_its_task_and_the_worker_goes_on() {
    let store = SaveSystem::new(PanickingBackend, 4);
    let write = store.write_raw_async(0, vec![1], BTreeMap::new()).unwrap();
    let delete = store.delete_slot_async(1).unwrap();
    let list = store.list_slots_async().unwrap();
    let exists = store.exists_async(0).unwrap();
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
        finished(list),
        Err(PersistenceError::WorkerPanicked(
            "a panic with a non-string payload".to_owned()
        ))
    );
    assert_eq!(finished(exists), Ok(false));
}

/// A backend whose reads, writes, deletes and listings all fail, naming the
/// key.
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
        Err(PersistenceError::IO("cannot list".to_owned()))
    }
}

#[test]
fn the_store_keeps_its_failed_writes_until_they_are_taken() {
    let store = SaveSystem::new(FailingBackend, 4);
    let write = store.write_raw_async(0, vec![1], BTreeMap::new()).unwrap();
    drop(store.read_raw_async(0).unwrap());
    drop(store.exists_async(0).unwrap());
    drop(store.list_slots_async().unwrap());
    drop(store.delete_slot_async(1).unwrap());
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
    drop(store.write_raw_async(0, vec![1], BTreeMap::new()).unwrap());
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
        drop(store.write_raw_async(slot, vec![1], BTreeMap::new()).unwrap());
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
    let write = store.write_raw_async(0, vec![1], BTreeMap::new()).unwrap();
    assert!(!write.is_done());

    gate.open();
    store.flush(LONG).unwrap();
    assert!(write.is_done());
}

#[test]
fn flush_counts_only_the_operations_still_unfinished() {
    let (store, gate) = gated_store();
    let exists = store.exists_async(0).unwrap();
    store.flush(LONG).unwrap();
    finished(exists).unwrap();

    let first = store.write_raw_async(0, vec![1], BTreeMap::new()).unwrap();
    let second = store.write_raw_async(1, vec![2], BTreeMap::new()).unwrap();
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
    let worker = super::Worker::new();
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
            slot_index: 0,
            interval_seconds: 1.0,
            payload_factory: Box::new(move || {
                *counter.lock().unwrap() += 1;
                Ok((vec![1], BTreeMap::new()))
            }),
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
