use std::path::Path;

use crate::hosting::abi::{ManagedHostKind, validate_managed_abi};
use crate::hosting::nativeaot::ManagedVersionFn;
use crate::hosting::runtime::{CoreClrRuntime, ScriptingError};

pub(super) fn require_managed_abi(
    runtime: &CoreClrRuntime,
    host_kind: ManagedHostKind,
    assembly_path: &Path,
    type_name: &str,
    method_name: &str,
) -> Result<(), ScriptingError> {
    // SAFETY: every managed ABI version entry is a parameterless
    // `UnmanagedCallersOnly` method returning `int`, the `ManagedVersionFn`
    // signature.
    let version: ManagedVersionFn =
        unsafe { runtime.get_function_pointer(assembly_path, type_name, method_name) }
            .map_err(callback_error(type_name, method_name))?;
    // SAFETY: the version entry takes no arguments and only returns a value.
    let actual = unsafe { version() };
    validate_managed_abi(actual, host_kind)
}

/// Name the method in a failed managed callback lookup.
///
/// Shared by all of the `CoreClrHost` dispatcher resolution paths
/// (`ScriptBridge`/`DataBridge`, `PlayModeRuntime`, the generated per-project
/// `GeneratedRuntimeBootstrap`, and the assembly hot-plug lifecycle entry
/// points), so a load failure reports which callback it was resolving.
pub(super) fn callback_error<'a>(
    type_name: &'a str,
    method_name: &'a str,
) -> impl FnOnce(ScriptingError) -> ScriptingError + 'a {
    move |error| match error {
        ScriptingError::LoadFailed(code) => ScriptingError::FunctionNotFound {
            type_name: type_name.to_owned(),
            method_name: format!(
                "{method_name}: load_assembly_and_get_function_pointer failed with code {code:#010x}"
            ),
        },
        other => other,
    }
}
