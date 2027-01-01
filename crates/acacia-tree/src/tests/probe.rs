use super::{CallbacksFallback, CallbacksSlot, Probe, UpgradeSlot};
use crate::error::TreeError;
use crate::reader::{LoadMode, TreeReader};
use crate::upgrade::{SerializationCallbacks, StoredFields, Upgradable};
use acacia_binary::Table;
use alloc::string::ToString;
use core::marker::PhantomData;

/// A type whose every hook fails.
struct Failing;

impl SerializationCallbacks for Failing {
    fn on_before_save(&mut self) -> Result<(), TreeError> {
        Err(TreeError::new("save"))
    }

    fn on_after_load(&mut self) -> Result<(), TreeError> {
        Err(TreeError::new("load"))
    }
}

impl Upgradable for Failing {
    fn upgrade(&mut self, from_version: i32, _: &mut StoredFields<'_, '_>) -> Result<(), TreeError> {
        Err(TreeError::new(from_version.to_string()))
    }
}

/// A type with no hook.
struct Plain;

#[test]
fn a_probe_returns_the_error_of_the_hook_it_calls() {
    let probe = &Probe(PhantomData::<Failing>);
    assert_eq!(probe.before_save(&mut Failing), Err(TreeError::new("save")));
    assert_eq!(probe.after_load(&mut Failing), Err(TreeError::new("load")));
    let mut reader = TreeReader::new(LoadMode::Strict);
    assert_eq!(
        probe.finish(&mut reader, &mut Failing, 7, &Table::new(), 0, &[]),
        Err(TreeError::new("7"))
    );
}

#[test]
fn a_type_without_hooks_has_nothing_to_fail() {
    let probe = &Probe(PhantomData::<Plain>);
    assert_eq!(probe.before_save(&mut Plain), Ok(()));
    assert_eq!(probe.after_load(&mut Plain), Ok(()));
}
