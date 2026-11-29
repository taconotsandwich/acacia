use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, OnceLock};

use acacia_shader::ShaderLibrary;
use acacia_shader_aot::{ShaderBackend, build_shader_library};
use acacia_shader_groups::CrateRegistry;

type Key = (ShaderBackend, Vec<(&'static str, usize, usize)>);
type Slot = Arc<OnceLock<Arc<ShaderLibrary>>>;

/// The library for `registries`, compiled once per process. It depends on
/// nothing else, and a scene matrix would otherwise pay for a whole Metal
/// compile per app.
pub(crate) fn shared_library(
    registries: &[CrateRegistry],
    backend: ShaderBackend,
) -> Arc<ShaderLibrary> {
    static LIBRARIES: Mutex<BTreeMap<Key, Slot>> = Mutex::new(BTreeMap::new());
    let names = registries
        .iter()
        .map(|(name, sets)| (*name, sets.as_ptr() as usize, sets.len()))
        .collect();
    let slot = Arc::clone(
        LIBRARIES
            .lock()
            .unwrap()
            .entry((backend, names))
            .or_default(),
    );
    Arc::clone(slot.get_or_init(|| Arc::new(build_shader_library(registries, &[backend]).unwrap())))
}
