//! Reading a plugin's description and running its `load`, whether the plugin came
//! from a library file or was linked into this executable.

use core::ffi::{CStr, c_char};

use crate::abi::{LibMeta, PLUGIN_ABI, PLUGIN_OK, PluginHost, PluginInfo};
use crate::exports::ExportedFunction;
use crate::host::HOST;

#[derive(Debug, thiserror::Error)]
pub enum PluginFault {
    #[error("ABI version mismatch: expected {expected}, got {got}")]
    AbiMismatch { expected: u32, got: u32 },

    #[error("plugin `{library}` declares no exports, load or unload")]
    EmptyPlugin { library: String },

    #[error("plugin in library `{library}` is invalid: {reason}")]
    InvalidPlugin { library: String, reason: String },

    #[error("plugin `{library}` failed to load (status {status}): {message}")]
    LoadFailed {
        library: String,
        status: i32,
        message: String,
    },
}

/// A plugin whose description checked out. Its `load` has not run yet.
///
/// Only [`read_description`] builds one, so its caller's contract covers the
/// plugin's `load` and `unload`.
pub(crate) struct DescribedPlugin {
    pub(crate) meta: LibMeta,
    pub(crate) exports: Vec<String>,
    /// Each export's function and signature, in the order of `exports`.
    pub(crate) functions: Vec<ExportedFunction>,
    load: Option<unsafe extern "C" fn(*const PluginHost) -> i32>,
    pub(crate) unload: Option<unsafe extern "C" fn()>,
}

impl DescribedPlugin {
    /// Run the plugin's `load`, then publish its exports. On failure the plugin gets
    /// no `unload`, and the message is whatever it last gave `set_error` on this
    /// thread.
    pub(crate) fn run_load(&self) -> Result<(), PluginFault> {
        if let Some(load) = self.load {
            crate::last_error::store_last_error(c"".to_owned());
            // SAFETY: `load` comes from a description whose reader's caller vouched
            // that it stays mapped and is sound to run. `HOST` is a static it only
            // reads.
            let status = unsafe { load(&HOST) };
            if status != PLUGIN_OK {
                // SAFETY: `get_last_error` returns this thread's NUL-terminated
                // message, which stays valid until the thread sets another, after
                // this copy.
                let message = unsafe { CStr::from_ptr(crate::get_last_error().cast()) };
                let message = match message.to_string_lossy() {
                    message if message.is_empty() => "it gave no reason".to_owned(),
                    message => message.into_owned(),
                };
                return Err(PluginFault::LoadFailed {
                    library: self.meta.name.clone(),
                    status,
                    message,
                });
            }
        }
        crate::exports::publish(
            &self.meta.name,
            self.exports.iter().map(String::as_str).zip(&self.functions),
        );
        Ok(())
    }
}

/// Validate what a plugin's entry returned. `library` names it in errors raised
/// before its own name can be read.
///
/// # Safety
/// `info` must be null or point to the description of a trusted acacia plugin
/// whose `load` and `unload` are sound to run, and the description and the code
/// it names must stay valid while the plugin is loaded.
pub(crate) unsafe fn read_description(info: *const PluginInfo, library: &str) -> Result<DescribedPlugin, PluginFault> {
    let invalid = |reason: &str| PluginFault::InvalidPlugin {
        library: library.to_owned(),
        reason: reason.to_owned(),
    };

    if info.is_null() {
        return Err(invalid("its entry returned null"));
    }
    // Every ABI version starts with these two fields. Read them before trusting
    // the rest of the layout.
    // SAFETY: `info` is non-null and, under every plugin ABI, points at a
    // description that starts with these two `u32` fields, which this function's
    // `# Safety` section keeps valid.
    let (struct_size, abi_version) = unsafe { ((*info).struct_size, (*info).abi_version) };
    if abi_version != PLUGIN_ABI {
        return Err(PluginFault::AbiMismatch {
            expected: PLUGIN_ABI,
            got: abi_version,
        });
    }
    if (struct_size as usize) < size_of::<PluginInfo>() {
        return Err(invalid("its description is smaller than this ABI's"));
    }
    // SAFETY: the description matches this ABI and is at least `PluginInfo`'s
    // size, so it is a whole `PluginInfo`, valid while it is borrowed here.
    let info = unsafe { &*info };

    // SAFETY: under `PLUGIN_ABI`, `name` and `version` are null or NUL-terminated
    // strings in the plugin's static data, valid with its description;
    // `read_c_str` handles the null case.
    let name = unsafe { read_c_str(info.name) }.ok_or_else(|| invalid("its name is null or not UTF-8"))?;
    // SAFETY: as for `name` above.
    let version = unsafe { read_c_str(info.version) }.ok_or_else(|| invalid("its version is null or not UTF-8"))?;

    if info.export_count == 0 && info.load.is_none() && info.unload.is_none() {
        return Err(PluginFault::EmptyPlugin { library: name });
    }
    if info.export_count != 0 && info.exports.is_null() {
        return Err(invalid("it declares exports through a null table"));
    }
    let exports = if info.export_count == 0 {
        &[]
    } else {
        // SAFETY: `exports` was checked non-null and `export_count` non-zero above;
        // under `PLUGIN_ABI` it addresses `export_count` initialized `PluginExport`
        // values in the plugin's static data, valid while the slice is used.
        unsafe { core::slice::from_raw_parts(info.exports, info.export_count) }
    };

    let mut export_names = Vec::with_capacity(exports.len());
    let mut functions = Vec::with_capacity(exports.len());
    for export in exports {
        // SAFETY: each export's `name` comes from the table read above: null or a
        // NUL-terminated static string in the plugin, as `read_c_str` requires.
        let export_name =
            unsafe { read_c_str(export.name) }.ok_or_else(|| invalid("an export's name is null or not UTF-8"))?;
        if export.function.is_null() {
            return Err(invalid("an export has a null function"));
        }
        let signature = if export.signature.is_null() {
            None
        } else {
            // SAFETY: a non-null signature is, like the name, a NUL-terminated
            // static string in the plugin.
            Some(unsafe { read_c_str(export.signature) }.ok_or_else(|| invalid("an export's signature is not UTF-8"))?)
        };
        export_names.push(export_name);
        functions.push(ExportedFunction {
            address: export.function as usize,
            signature,
        });
    }

    Ok(DescribedPlugin {
        meta: LibMeta { name, version },
        exports: export_names,
        functions,
        load: info.load,
        unload: info.unload,
    })
}

/// Read a null-terminated UTF-8 string from a raw pointer.
///
/// # Safety
/// The pointer must be null or point to a valid null-terminated byte sequence.
unsafe fn read_c_str(ptr: *const c_char) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    // SAFETY: `ptr` was checked non-null above, and this function's `# Safety`
    // section requires it to address a NUL-terminated byte sequence; the bytes are
    // copied into an owned `String` before returning, so the borrow ends here.
    let cstr = unsafe { CStr::from_ptr(ptr) };
    cstr.to_str().ok().map(|s| s.to_owned())
}

#[cfg(all(test, feature = "std"))]
#[path = "tests/description/mod.rs"]
mod tests;
