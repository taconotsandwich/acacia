mod preflight;

#[cfg(test)]
#[path = "tests/bounded_wasm/mod.rs"]
mod tests;

#[cfg(test)]
use std::collections::BTreeSet;

#[cfg(test)]
use wasmparser::ExternalKind;
use wasmparser::{Encoding, Parser, Payload, Validator, WasmFeatures};

use self::preflight::{REVIEWED_CORE_WASM_LIMITS, preflight_core_module};

#[derive(Debug, Eq, PartialEq)]
pub(crate) struct ValidatedCoreWasm {
    #[cfg(test)]
    function_exports: BTreeSet<String>,
    code_body_count: u32,
}

impl ValidatedCoreWasm {
    #[cfg(test)]
    pub(crate) fn into_function_exports(self) -> BTreeSet<String> {
        self.function_exports
    }

    pub(crate) fn code_body_count(&self) -> u32 {
        self.code_body_count
    }
}

pub(crate) fn validate_bounded_core_wasm(bytes: &[u8]) -> Result<ValidatedCoreWasm, String> {
    validate_bounded_core_wasm_with_limits(bytes, REVIEWED_CORE_WASM_LIMITS)
}

fn validate_bounded_core_wasm_with_limits(
    bytes: &[u8],
    limits: preflight::CoreWasmLimits,
) -> Result<ValidatedCoreWasm, String> {
    preflight_core_module(bytes, limits)?;
    Validator::new_with_features(WasmFeatures::WASM2)
        .validate_all(bytes)
        .map_err(|error| format!("invalid bounded core WebAssembly module: {error}"))?;

    let mut parser = Parser::new(0);
    parser.set_features(WasmFeatures::WASM2);
    #[cfg(test)]
    let mut function_exports = BTreeSet::new();
    let mut code_body_count = 0_u32;
    for payload in parser.parse_all(bytes) {
        match payload
            .map_err(|error| format!("inspect bounded core WebAssembly module: {error}"))?
        {
            Payload::Version {
                encoding: Encoding::Module,
                ..
            } => {}
            Payload::Version {
                encoding: Encoding::Component,
                ..
            } => {
                return Err(
                    "bounded WebAssembly validator accepted a component instead of a core module"
                        .to_owned(),
                );
            }
            #[cfg(test)]
            Payload::ExportSection(section) => {
                for export in section {
                    let export = export.map_err(|error| {
                        format!("inspect bounded core WebAssembly export: {error}")
                    })?;
                    if export.kind == ExternalKind::Func {
                        function_exports.insert(export.name.to_owned());
                    }
                }
            }
            Payload::CodeSectionStart { count, .. } => code_body_count = count,
            _ => {}
        }
    }
    Ok(ValidatedCoreWasm {
        #[cfg(test)]
        function_exports,
        code_body_count,
    })
}
