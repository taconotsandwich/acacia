use std::collections::HashSet;
use std::fmt;

use acacia_ecs::{IncludeInactive, World};
use {acacia_script_fields::ScriptReferenceTable, acacia_scripting_core::ManagedScriptStore};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct LiveHandleAlias {
    pub(super) handle: u64,
}

impl fmt::Display for LiveHandleAlias {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "two live managed objects alias GC handle {}",
            self.handle
        )
    }
}

pub(super) fn collect_live_gc_handles(world: &World) -> Result<HashSet<u64>, LiveHandleAlias> {
    let mut handles = HashSet::new();
    if let Some(store) = world.get_resource::<ManagedScriptStore>() {
        for (_, _, entry) in store.iter() {
            let handle = entry.slot().gc_handle;
            if handle != 0 && !handles.insert(handle) {
                return Err(LiveHandleAlias { handle });
            }
        }
    }
    let mut duplicate = None;
    world.for_each_component::<ScriptReferenceTable>(IncludeInactive, |_, table| {
        if duplicate.is_some() {
            return;
        }
        for (_, entry) in table.iter() {
            let handle = entry.gc_handle().0;
            if handle != 0 && !handles.insert(handle) {
                duplicate = Some(LiveHandleAlias { handle });
                return;
            }
        }
    });
    if let Some(error) = duplicate {
        return Err(error);
    }
    Ok(handles)
}
