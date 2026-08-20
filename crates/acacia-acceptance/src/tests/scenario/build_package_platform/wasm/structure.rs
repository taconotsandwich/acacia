use std::collections::BTreeSet;

use crate::bounded_wasm::validate_bounded_core_wasm;

pub(super) fn function_exports(bytes: &[u8]) -> Result<BTreeSet<String>, String> {
    validate_bounded_core_wasm(bytes)
        .map(|module| module.into_function_exports())
        .map_err(|error| format!("invalid WebAssembly module: {error}"))
}
